// Usage: node scripts/with-env.mjs <dev-local|dev-cloud|production> <next command and arguments>
// Loads env/<name>.env, then runs Next.js. Variables already set in the real environment win over the file.
import { spawn } from "node:child_process";
import { createRequire } from "node:module";

const ENV_NAMES = ["dev-local", "dev-cloud", "production"];
const [name, ...nextArgs] = process.argv.slice(2);

if (!ENV_NAMES.includes(name) || nextArgs.length === 0) {
  console.error(`Usage: node scripts/with-env.mjs <${ENV_NAMES.join("|")}> <next command> [args]`);
  process.exit(2);
}

process.loadEnvFile(new URL(`../env/${name}.env`, import.meta.url));

const nextBin = createRequire(import.meta.url).resolve("next/dist/bin/next");
const child = spawn(process.execPath, [nextBin, ...nextArgs], { stdio: "inherit" });

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => child.kill(signal));
}
child.on("exit", (code, signal) => process.exit(code ?? (signal ? 1 : 0)));
