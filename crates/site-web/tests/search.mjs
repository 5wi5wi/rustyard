import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const web = resolve(process.argv[2]);
const glue = await import(pathToFileURL(join(web, "home.js")));
glue.initSync({ module: readFileSync(join(web, "home_bg.wasm")) });

const { data, runs, finds } = JSON.parse(readFileSync(0, "utf8"));
const search = new glue.Search(data);
process.stdout.write(
  JSON.stringify({
    runs: runs.map((args) => JSON.parse(search.run(...args))),
    finds: finds.map((args) => JSON.parse(search.find(...args))),
  }),
);
