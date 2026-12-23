# rustyard.store/votes

A Cloudflare Worker that keeps app requests, their votes, and counts of searches on rustyard.store that find nothing. An app request names a program that has no Rust alternative on Rustyard yet. Nobody needs an account.

## How it works

| Request | Body | Answer |
|---|---|---|
| `GET /votes/v1/requests` | | `{"requests": [{"id", "name", "votes", "building"}]}`: the approved ones, most votes first |
| `POST /votes/v1/vote` | `{"request", "device"}` | `{"votes", "voted", "limited"}` |
| `DELETE /votes/v1/vote` | `{"request", "device"}` | The same, with the vote taken back |
| `POST /votes/v1/requests` | `{"name", "device"}` | The same, with `id` and `listed`. Makes a request with one vote, or votes for the one with that name |
| `POST /votes/v1/misses` | `{"term", "kind"}` | `204`, always |

- Every call that writes needs `Content-Type: application/json`, `Origin: https://rustyard.store` and a body of at most 1 KB. There are no CORS headers, so other sites cannot call it.
- Errors are `{"error": …}` with a 4xx or 503 status. `declined` means a maintainer rejected that name, `full` that too many requests wait.
- A new request is pending. It is public only once a maintainer approves it.
- The site's pages carry the names and counts from the last hourly build, so they work while the Worker is down.
- `src/input.rs`, `src/limits.rs`, `src/hash.rs` and `src/store.rs` hold the decisions and are covered by `cargo test`, which runs the SQL in SQLite. `src/lib.rs` is the Workers shell.

## Limits

| What | Limit |
|---|---|
| A device, for one request | 1 vote |
| A network, for one request | 5 tries a day |
| A network, for all requests | 40 tries a day |
| A network, new requests | 5 a day |
| A network, all calls | 20 a minute |
| Requests waiting for approval | 2,000 |
| Different failed searches | 5,000 a day |

They are in `src/limits.rs`, but for the calls a minute, which are in `wrangler.jsonc`. A network is an IPv4 address or an IPv6 /64. Phone networks, schools and offices share one, so it gets more than one vote. A vote that is taken back gives no try back. Someone who clears the browser and changes network can vote again: only accounts would stop that.

## Privacy

- **Votes:** the page makes a random ID at the first vote or request and keeps it in the browser. The Worker stores only an HMAC-SHA-256 of it that differs for each request, so votes cannot be tied together. It stays as long as the vote does.
- **Limits:** the address is stored only as an HMAC-SHA-256 that differs each day, and is deleted after two days.
- **Failed searches:** the day, the term, its kind (`none` or `weak`) and a count. Nothing about who searched. The address is used for the calls a minute and not stored. A term with an `@`, a slash or a long number, or that is long, is not counted (`crates/core/src/failed_search.rs`). Terms seen fewer than 3 times are deleted after 30 days, the rest after 12 months.
- Requests are not logged. An error is logged without the request.
- The hashes need the secret `VOTE_KEY`. If it changes, everyone can vote again.

## Look after requests

`cargo xtask votes` lists, approves, rejects, marks and renames requests, and shows the searches that failed most. It needs `npx wrangler login` with access to the account. Terms are what people typed: do not publish them.

## Run and test

```sh
cd votes-worker
cargo test
echo "VOTE_KEY=$(openssl rand -hex 32)" > .dev.vars
npx wrangler d1 migrations apply rustyard-votes --local
npx wrangler dev
```

`.dev.vars` is for this computer only. Git ignores it. `--var SITE:http://localhost:8787` accepts pages served from another address.

## Set up

1. In Cloudflare, check that the DNS record of `rustyard.store` is proxied and that no other route covers `/votes/*`.
2. Create the database and put its ID in `wrangler.jsonc`:

   ```sh
   npx wrangler d1 create rustyard-votes
   ```

3. Store the key the hashes need. The value never passes through the terminal's history:

   ```sh
   openssl rand -hex 32 | npx wrangler secret put VOTE_KEY
   ```

4. Give the `CLOUDFLARE_API_TOKEN` that CI uses **D1 Edit** on the account, next to what [the API](../worker/README.md#deploy) needs.
5. Set the route to **Fail open**, so a used-up quota falls through to the site's own 404.

## Deploy

`.github/workflows/votes-worker.yml` tests every change and deploys from `main`, database migrations first. While `database_id` is zeros it does not deploy.
