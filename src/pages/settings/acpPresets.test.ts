import { describe, expect, it } from "vitest";
import {
  ACP_TEMPLATES,
  detectAcpTemplate,
  formatAcpCommandLine,
  resolveAcpArgsForDisplay,
} from "./acpPresets";

describe("acpPresets", () => {
  it("detects standard GPT, Claude, Gemini, OpenCode, Antigravity, and Pi ACP profiles", () => {
    expect(
      detectAcpTemplate({
        acp_command: "npx",
        acp_args: ["-y", "@agentclientprotocol/codex-acp"],
      })?.id,
    ).toBe("codex-npx");
    expect(
      detectAcpTemplate({
        acp_command: "C:\\Program Files\\nodejs\\npx.cmd",
        acp_args: ["-y", "@agentclientprotocol/claude-agent-acp"],
      })?.id,
    ).toBe("claude-npx");
    expect(
      detectAcpTemplate({
        acp_command: "codex-acp",
        acp_args: [],
      })?.id,
    ).toBe("codex-npx");
    expect(
      detectAcpTemplate({
        acp_command: "gemini",
        acp_args: ["--experimental-acp"],
      })?.id,
    ).toBe("gemini-cli");
    expect(
      detectAcpTemplate({
        acp_command: "opencode",
        acp_args: ["acp"],
      })?.id,
    ).toBe("opencode");
    expect(
      detectAcpTemplate({
        acp_command: "pi-acp",
        acp_args: [],
      })?.id,
    ).toBe("pi-acp");
    expect(
      detectAcpTemplate({
        acp_command: "custom-agent-acp",
        acp_args: ["--stdio"],
      }),
    ).toBeNull();
  });

  it("keeps empty args empty for standalone ACP adapters while defaulting agy", () => {
    expect(resolveAcpArgsForDisplay({ acp_command: null, acp_args: [] })).toEqual(["acp"]);
    expect(resolveAcpArgsForDisplay({ acp_command: "agy", acp_args: [] })).toEqual(["acp"]);
    expect(resolveAcpArgsForDisplay({ acp_command: "codex-acp", acp_args: [] })).toEqual([]);
    expect(
      formatAcpCommandLine({
        acp_command: "npx",
        acp_args: ["-y", "@agentclientprotocol/codex-acp"],
      }),
    ).toBe("npx -y @agentclientprotocol/codex-acp");
    expect(ACP_TEMPLATES.some((tpl) => tpl.id === "codex-npx" && tpl.supportsInAppAuth)).toBe(true);
  });
});
