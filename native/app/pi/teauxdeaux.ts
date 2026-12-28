// Two tools for Pi: read the board, and propose changes that a person approves.
import { execFile } from "node:child_process";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";

const BIN = process.env.TDX_BIN || "tdx";
const READ = new Set(["now", "list", "find", "show", "lists", "history", "pad"]);
const WRITE = new Set(["add", "done", "open", "drop", "start", "stop", "stage", "when", "flag", "tag", "rename", "note", "sub", "delete", "undo"]);

function tdx(args: string[]): Promise<string> {
	return new Promise((resolve) => {
		// "--" keeps task text that starts with a dash from being read as an option.
		execFile(BIN, ["--as", "pi", "--json", "--", ...args], { timeout: 20000, maxBuffer: 4 << 20 }, (err, out, stderr) =>
			resolve(err ? `error: ${(stderr || err.message).trim()}` : out.trim() || "ok"),
		);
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
}
