import React from "react";
import ReactDOM from "react-dom/client";
import {
  applyFont,
  applyFontSize,
  applyTheme,
  readStoredFont,
  readStoredFontSize,
  readStoredTheme,
} from "@/lib/theme";
import { AppRoot, createAppQueryClient } from "./AppRoot";

export function bootstrapApp(root: HTMLElement): void {
  const initialTheme = readStoredTheme();
  const initialFont = readStoredFont();
  const initialFontSize = readStoredFontSize();
  applyTheme(initialTheme);
  applyFont(initialFont);
  applyFontSize(initialFontSize);

  ReactDOM.createRoot(root).render(
    <React.StrictMode>
      <AppRoot
        initialTheme={initialTheme}
        initialFont={initialFont}
        initialFontSize={initialFontSize}
        queryClient={createAppQueryClient()}
      />
    </React.StrictMode>,
  );
}
