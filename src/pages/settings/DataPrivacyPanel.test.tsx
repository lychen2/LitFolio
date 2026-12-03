import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToString } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { I18nProvider } from "@/i18n/I18nProvider";
import { DataPrivacyPanel, endpointText } from "./DataPrivacyPanel";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: vi.fn() }));

describe("DataPrivacyPanel", () => {
  it("explains what AI requests send", () => {
    const html = renderPrivacyPanel();

    expect(html).toContain("Export diagnostics log");
    expect(html).toContain("Data sent by AI requests");
    expect(html).toContain("Translation sends the selected text");
    expect(html).toContain("Per-paper Q&amp;A sends the question");
    expect(html).toContain("Topic surveys send the topic");
    expect(html).not.toContain("Library Q&amp;A");
  });

  it("formats ACP and OpenAI endpoints clearly", () => {
    expect(endpointText(null, "None")).toBe("None");
    expect(
      endpointText(
        {
          name: "Antigravity ACP",
          provider: "acp",
          base_url: "",
          api_key: "",
          acp_command: "agy",
          acp_args: ["acp"],
          chat_model: "gemini-4-neon-high",
          embed_model: null,
          max_tokens: 1024,
          temperature: 0.3,
        },
        "None",
      ),
    ).toBe("ACP (agy acp) · gemini-4-neon-high");
    expect(
      endpointText(
        {
          name: "ChatGPT ACP (Codex)",
          provider: "acp",
          base_url: "",
          api_key: "",
          acp_command: "npx",
          acp_args: ["-y", "@agentclientprotocol/codex-acp"],
          chat_model: "",
          embed_model: null,
          max_tokens: 1024,
          temperature: 0.3,
        },
        "None",
      ),
    ).toBe("ACP (npx -y @agentclientprotocol/codex-acp) · default");
    expect(
      endpointText(
        {
          name: "Pi ACP",
          provider: "acp",
          base_url: "",
          api_key: "",
          acp_command: "pi-acp",
          acp_args: [],
          chat_model: "",
          embed_model: null,
          max_tokens: 1024,
          temperature: 0.3,
        },
        "None",
      ),
    ).toBe("ACP (pi-acp) · default");
    expect(
      endpointText(
        {
          name: "OpenAI",
          provider: "openai",
          base_url: "https://api.openai.com/v1",
          api_key: "",
          chat_model: "gpt-4o-mini",
          embed_model: null,
          max_tokens: 1024,
          temperature: 0.3,
        },
        "None",
      ),
    ).toBe("https://api.openai.com/v1 · gpt-4o-mini");
  });
});

function renderPrivacyPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return renderToString(
    <I18nProvider lang="en">
      <QueryClientProvider client={client}>
        <DataPrivacyPanel />
      </QueryClientProvider>
    </I18nProvider>,
  );
}
