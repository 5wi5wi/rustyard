const MAINTAINER = "waiting on maintainer";
const AUTHOR = "waiting on author";
const BLOCKED = "blocked";
const TURNS = [MAINTAINER, AUTHOR, BLOCKED];
const TEAM = ["OWNER", "MEMBER", "COLLABORATOR"];
const REVIEW_COMMENT = "<!-- rustyard-review -->";

const QUERY = `query($owner: String!, $repo: String!, $cursor: String) {
  repository(owner: $owner, name: $repo) {
    defaultBranchRef { name }
    pullRequests(states: OPEN, first: 20, after: $cursor) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number isDraft mergeable baseRefName authorAssociation
        author { login __typename }
        labels(first: 50) { nodes { name } }
        comments(last: 50) { nodes { body createdAt authorAssociation author { login __typename } } }
        latestReviews(first: 20) { nodes { state submittedAt authorAssociation } }
        timelineItems(last: 100, itemTypes: [LABELED_EVENT]) {
          nodes { ... on LabeledEvent { createdAt actor { __typename } label { name } } }
        }
        commits(last: 1) { nodes { commit { committedDate statusCheckRollup { contexts(first: 100) { nodes {
          __typename
          ... on CheckRun { name status conclusion startedAt checkSuite { workflowRun { workflow { name } } } }
          ... on StatusContext { context state createdAt }
        } } } } } }
      }
    }
  }
}`;

function simplify(node, defaultBranch) {
  const { commit } = node.commits.nodes[0];
  return {
    number: node.number,
    draft: node.isDraft,
    conflict: node.mergeable === "CONFLICTING",
    stacked: node.baseRefName !== defaultBranch,
    author: node.author?.login,
    botAuthor: node.author?.__typename === "Bot",
    teamAuthor: TEAM.includes(node.authorAssociation),
    pushedAt: commit.committedDate,
    labels: node.labels.nodes.map((l) => l.name),
    labeled: node.timelineItems.nodes.map((e) => ({
      name: e.label.name,
      at: e.createdAt,
      byHand: e.actor?.__typename !== "Bot",
    })),
    comments: node.comments.nodes.map((c) => ({
      body: c.body,
      at: c.createdAt,
      author: c.author?.login,
      bot: c.author?.__typename === "Bot",
    })),
    changesRequestedAt: node.latestReviews.nodes
      .filter((r) => r.state === "CHANGES_REQUESTED" && TEAM.includes(r.authorAssociation))
      .map((r) => r.submittedAt)
      .sort()
      .at(-1),
    checks: latestChecks(commit.statusCheckRollup?.contexts.nodes ?? []),
  };
}

function latestChecks(contexts) {
  const latest = new Map();
  for (const c of contexts) {
    const run = c.__typename === "CheckRun";
    const check = run
      ? { name: c.name, at: c.startedAt ?? "", running: c.status !== "COMPLETED", failed: ["FAILURE", "TIMED_OUT", "STARTUP_FAILURE"].includes(c.conclusion) }
      : { name: c.context, at: c.createdAt, running: ["PENDING", "EXPECTED"].includes(c.state), failed: ["FAILURE", "ERROR"].includes(c.state) };
    const key = `${run ? c.checkSuite?.workflowRun?.workflow.name : ""}/${check.name}`;
    if (!latest.has(key) || latest.get(key).at <= check.at) latest.set(key, check);
  }
  return [...latest.values()];
}

function setByHand(pr) {
  const last = pr.labeled.filter((e) => TURNS.includes(e.name) && pr.labels.includes(e.name)).at(-1);
  if (!last?.byHand) return null;
  if (last.name === BLOCKED) return last.name;
  const answered = pr.pushedAt > last.at || pr.comments.some((c) => c.author === pr.author && c.at > last.at);
  return answered ? null : last.name;
}

function appCheck(pr) {
  const body = pr.comments.filter((c) => c.bot && c.body.startsWith(REVIEW_COMMENT)).at(-1)?.body ?? "";
  const failed = [...body.matchAll(/^\| ([^`|]+?) \| ❌/gm)].map((m) => m[1]);
  return {
    waits: /^⏳/m.test(body),
    onlyVirusTotal: failed.length > 0 && failed.every((name) => name === "VirusTotal"),
  };
}

function authorSpokeLast(pr) {
  const last = pr.comments.filter((c) => !c.bot).at(-1);
  return !pr.teamAuthor && last?.author === pr.author && last.at > pr.pushedAt;
}

/** The label a pull request should carry and why, or null to leave its labels alone. */
function turn(pr) {
  const byHand = setByHand(pr);
  if (byHand) return { label: byHand, why: "set by hand" };
  if (pr.draft) return { label: BLOCKED, why: "draft" };
  if (pr.labels.includes("hold")) return { label: BLOCKED, why: "on hold" };
  if (pr.stacked) return { label: BLOCKED, why: "builds on another pull request" };
  if (pr.checks.some((c) => c.running)) return null;
  if (authorSpokeLast(pr)) return { label: MAINTAINER, why: "the author answered" };

  const fixer = pr.botAuthor ? MAINTAINER : AUTHOR;
  if (pr.conflict) return { label: fixer, why: "conflicts with the base branch" };
  if (pr.changesRequestedAt > pr.pushedAt) return { label: fixer, why: "changes requested" };

  const app = appCheck(pr);
  const failed = pr.checks.filter((c) => c.failed).map((c) => c.name);
  if (failed.length > 0) {
    const stopped = app.onlyVirusTotal && failed.every((name) => name === "Verdict" || name === "verdict");
    return stopped
      ? { label: BLOCKED, why: "stopped by VirusTotal" }
      : { label: fixer, why: `failed: ${failed.join(", ")}` };
  }
  if (app.waits) return { label: BLOCKED, why: "VirusTotal is still analysing" };
  return { label: MAINTAINER, why: "ready to review or merge" };
}

async function run({ github, context, core, dryRun = false }) {
  const { owner, repo } = context.repo;
  let cursor = null;
  do {
    const { repository } = await github.graphql(QUERY, { owner, repo, cursor });
    const { nodes, pageInfo } = repository.pullRequests;
    for (const node of nodes) {
      const pr = simplify(node, repository.defaultBranchRef.name);
      const next = turn(pr);
      core.info(`#${pr.number}: ${next ? `${next.label} (${next.why})` : "checks are running"}`);
      if (!next || dryRun) continue;
      const issue = { owner, repo, issue_number: pr.number };
      if (!pr.labels.includes(next.label)) {
        await github.rest.issues.addLabels({ ...issue, labels: [next.label] });
      }
      for (const name of TURNS.filter((t) => t !== next.label && pr.labels.includes(t))) {
        await github.rest.issues.removeLabel({ ...issue, name }).catch((e) => {
          if (e.status !== 404) throw e;
        });
      }
    }
    cursor = pageInfo.hasNextPage ? pageInfo.endCursor : null;
  } while (cursor);
}

module.exports = { turn, latestChecks, run };
