// Pi's tools: read the board, search and read the vault, and propose changes a person approves.
// Private tasks and notes never come through `--as pi`.
import { execFile } from "node:child_process";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";

const BIN = process.env.TDX_BIN || "tdx";
const READ = new Set(["now", "list", "find", "show", "lists", "history", "pad"]);
const WRITE = new Set(["add", "done", "open", "drop", "start", "stop", "stage", "when", "flag", "tag", "rename", "note", "sub", "delete", "undo"]);

function tdx(args: string[], input?: string, flags: string[] = []): Promise<string> {
	return new Promise((resolve) => {
		// "--" keeps task text that starts with a dash from being read as an option.
		const child = execFile(BIN, ["--as", "pi", "--json", ...flags, "--", ...args], { timeout: 20000, maxBuffer: 4 << 20 }, (err, out, stderr) =>
			resolve(err ? `error: ${(stderr || err.message).trim()}` : out.trim() || "ok"),
		);
		if (input !== undefined) child.stdin?.end(input);
	});
}

const say = (text: string) => ({ content: [{ type: "text" as const, text: text.slice(0, 40000) }], details: {} });
const Args = Type.Array(Type.String(), { minItems: 1 });

export default function (pi: ExtensionAPI) {
	pi.registerTool({
		name: "look",
		label: "Look",
		description:
			'Read the board. Examples: ["now"], ["list","today"], ["list","all"], ["list","inbox"], ["list","late"], ["list","ideas"], ["list","2027-01-05"], ["find","essay"], ["show","<id>"], ["lists"], ["pad"].',
		parameters: Type.Object({ args: Args }),
		async execute(_id, { args }, _signal, _update, ctx) {
			if (!READ.has(args[0]) || (args[0] === "pad" && args.length > 1)) return say(`error: "${args[0]}" is not a read command`);
			// The scratchpad is raw thought. It never goes to a model without a yes.
			if (args[0] === "pad" && !(await ctx.ui.confirm("Let Pi read the scratchpad?", "It will be sent to the model you are using."))) return say("declined by the person");
			return say(await tdx(args));
		},
	});

	pi.registerTool({
		name: "change",
		label: "Change",
		description:
			'Propose edits; the person approves them all at once. Each entry is one command: ["add","call mum tomorrow 4pm #personal !imp"], ["done","<id>"], ["drop","<id>"], ["when","<id>","friday 3pm"], ["when","<id>","none"], ["stage","<id>","next|doing|waiting|later"], ["flag","<id>","urgent|important|both|none"], ["tag","<id>","<list>"], ["rename","<id>","<title>"], ["note","<id>","<text>"], ["sub","<id>","<title>"], ["delete","<id>"].',
		parameters: Type.Object({ why: Type.String({ description: "One short line: what this does" }), commands: Type.Array(Args, { minItems: 1, maxItems: 60 }) }),
		async execute(_id, { why, commands }, _signal, _update, ctx) {
			const bad = commands.find((c) => !WRITE.has(c[0]));
			if (bad) return say(`error: "${bad[0]}" is not a change command`);
			const lines: string[] = [];
			for (const c of commands) {
				let what = c[1] ?? "";
				if (c[0] !== "add" && what) {
					try {
						what = JSON.parse(await tdx(["show", what])).title;
					} catch {
						return say(`error: no task ${c[1]}`);
					}
				}
				lines.push(`${c[0]}  ${what}${c[2] ? `  →  ${c.slice(2).join(" ")}` : ""}`);
			}
			if (!(await ctx.ui.confirm(why, lines.join("\n")))) return say("declined by the person");
			const out: string[] = [];
			for (const c of commands) out.push(await tdx(c));
			return say(out.join("\n"));
		},
	});

	pi.registerTool({
		name: "search",
		label: "Search",
		description: "Search every task and every note in the vault, by words and by meaning. Returns passages with where each one is. Use it before answering anything about what the person wrote, planned or decided.",
		parameters: Type.Object({ query: Type.String() }),
		async execute(_id, { query }) {
			return say(await tdx(["search", query]));
		},
	});

	pi.registerTool({
		name: "read_note",
		label: "Read note",
		description: "Read one note in full, by the path that search gave.",
		parameters: Type.Object({ path: Type.String() }),
		async execute(_id, { path }) {
			const t = await tdx(["read", path]);
			return say(t.startsWith('"') ? JSON.parse(t) : t);
		},
	});

	pi.registerTool({
		name: "save_note",
		label: "Save note",
		description: "Write a new Markdown note, or add to the end of one. The person approves it first. It cannot replace what is already written.",
		parameters: Type.Object({ path: Type.String({ description: "Path in the vault, such as uni/Tides.md" }), text: Type.String(), append: Type.Optional(Type.Boolean()) }),
		async execute(_id, { path, text, append }, _signal, _update, ctx) {
			if (!(await ctx.ui.confirm(append ? `Add to ${path}` : `New note ${path}`, text))) return say("declined by the person");
			return say(await tdx(["save", path], text, append ? ["--append"] : []));
		},
	});
}
