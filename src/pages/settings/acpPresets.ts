import type { LlmProfile } from "@/lib/api";
import type { TKey } from "@/i18n/dict";

export type AcpTemplateId =
  | "codex-npx"
  | "claude-npx"
  | "agy"
  | "gemini-cli"
  | "opencode"
  | "pi-acp";

export interface AcpTemplate {
  id: AcpTemplateId;
  label: string;
  profileName: string;
  command: string;
  args: string[];
  defaultModel: string;
  hintKey: TKey;
  supportsInAppAuth: boolean;
}

export const ACP_TEMPLATES: AcpTemplate[] = [
  {
    id: "codex-npx",
    label: "ChatGPT / Codex ACP",
    profileName: "ChatGPT ACP (Codex)",
    command: "npx",
    args: ["-y", "@agentclientprotocol/codex-acp"],
    defaultModel: "",
    hintKey: "settings.profile.acpTemplateHintCodex",
    supportsInAppAuth: true,
  },
  {
    id: "claude-npx",
    label: "Claude Code ACP",
    profileName: "Claude ACP",
    command: "npx",
    args: ["-y", "@agentclientprotocol/claude-agent-acp"],
    defaultModel: "",
    hintKey: "settings.profile.acpTemplateHintClaude",
    supportsInAppAuth: false,
  },
  {
    id: "agy",
    label: "Antigravity ACP (Gemini)",
    profileName: "Antigravity ACP",
    command: "agy",
    args: ["acp"],
    defaultModel: "gemini-4-neon-high",
    hintKey: "settings.profile.acpTemplateHintAgy",
    supportsInAppAuth: false,
  },
  {
    id: "gemini-cli",
    label: "Gemini CLI ACP",
    profileName: "Gemini CLI ACP",
    command: "gemini",
    args: ["--experimental-acp"],
    defaultModel: "",
    hintKey: "settings.profile.acpTemplateHintGemini",
    supportsInAppAuth: false,
  },
  {
    id: "opencode",
    label: "OpenCode ACP",
    profileName: "OpenCode ACP",
    command: "opencode",
    args: ["acp"],
    defaultModel: "",
    hintKey: "settings.profile.acpTemplateHintOpenCode",
    supportsInAppAuth: false,
  },
  {
    id: "pi-acp",
    label: "Pi ACP",
    profileName: "Pi ACP",
    command: "pi-acp",
    args: [],
    defaultModel: "",
    hintKey: "settings.profile.acpTemplateHintPi",
    supportsInAppAuth: false,
  },
];

function commandStem(raw: string | null | undefined): string {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return "";
  const base = trimmed.split(/[\\/]/).pop() ?? trimmed;
  return base.replace(/\.(?:exe|cmd|bat)$/i, "").toLowerCase();
}

export function detectAcpTemplate(
  profile: Pick<LlmProfile, "acp_command" | "acp_args">,
): AcpTemplate | null {
  const stem = commandStem(profile.acp_command);
  const args = profile.acp_args ?? [];
  const joinedArgs = args.join(" ").toLowerCase();

  if (!stem || stem === "agy") {
    return ACP_TEMPLATES.find((tpl) => tpl.id === "agy") ?? null;
  }
  if (stem.includes("codex") || joinedArgs.includes("codex-acp")) {
    return ACP_TEMPLATES.find((tpl) => tpl.id === "codex-npx") ?? null;
  }
  if (
    stem.includes("claude") ||
    joinedArgs.includes("claude-agent-acp") ||
    joinedArgs.includes("claude-code-acp")
  ) {
    return ACP_TEMPLATES.find((tpl) => tpl.id === "claude-npx") ?? null;
  }
  if (stem === "gemini" || joinedArgs.includes("gemini-cli")) {
    return ACP_TEMPLATES.find((tpl) => tpl.id === "gemini-cli") ?? null;
  }
  if (stem.includes("opencode") || joinedArgs.includes("opencode")) {
    return ACP_TEMPLATES.find((tpl) => tpl.id === "opencode") ?? null;
  }
  if (stem === "pi-acp" || joinedArgs.includes("pi-acp")) {
    return ACP_TEMPLATES.find((tpl) => tpl.id === "pi-acp") ?? null;
  }
  return null;
}

export function resolveAcpArgsForDisplay(
  profile: Pick<LlmProfile, "acp_command" | "acp_args">,
): string[] {
  if (profile.acp_args && profile.acp_args.length > 0) {
    return profile.acp_args;
  }
  const stem = commandStem(profile.acp_command);
  return !stem || stem === "agy" ? ["acp"] : [];
}

export function formatAcpCommandLine(
  profile: Pick<LlmProfile, "acp_command" | "acp_args">,
): string {
  const cmd = profile.acp_command?.trim() || "agy";
  const args = resolveAcpArgsForDisplay(profile);
  return [cmd, ...args].join(" ");
}
