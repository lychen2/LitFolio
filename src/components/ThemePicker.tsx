import { Check, Moon, Type, Sparkles } from "@/components/icons";
import { useI18n } from "@/i18n/I18nProvider";
import { AppearanceMode } from "./AppearanceMode";
import { useTheme } from "./ThemeProvider";
import type { ThemeId, FontId, FontSizeId } from "@/lib/theme";

const THEMES: Array<{ id: ThemeId; labelKey: "theme.violet" | "theme.warm" | "theme.blueprint"; hintKey: "theme.violetHint" | "theme.warmHint" | "theme.blueprintHint" }> = [
  { id: "violet", labelKey: "theme.violet", hintKey: "theme.violetHint" },
  { id: "warm", labelKey: "theme.warm", hintKey: "theme.warmHint" },
  { id: "blueprint", labelKey: "theme.blueprint", hintKey: "theme.blueprintHint" },
];

const FONTS: Array<{
  id: FontId;
  labelKey: "theme.fontRounded" | "theme.fontSystem" | "theme.fontSerif" | "theme.fontMono";
  hintKey: "theme.fontRoundedHint" | "theme.fontSystemHint" | "theme.fontSerifHint" | "theme.fontMonoHint";
  sampleKey: "theme.fontRoundedSample" | "theme.fontSystemSample" | "theme.fontSerifSample" | "theme.fontMonoSample";
  sampleStyle: React.CSSProperties;
}> = [
  {
    id: "rounded",
    labelKey: "theme.fontRounded",
    hintKey: "theme.fontRoundedHint",
    sampleKey: "theme.fontRoundedSample",
    sampleStyle: { fontFamily: '"Quicksand", "Nunito", "PingFang SC", sans-serif' },
  },
  {
    id: "system",
    labelKey: "theme.fontSystem",
    hintKey: "theme.fontSystemHint",
    sampleKey: "theme.fontSystemSample",
    sampleStyle: { fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif' },
  },
  {
    id: "serif",
    labelKey: "theme.fontSerif",
    hintKey: "theme.fontSerifHint",
    sampleKey: "theme.fontSerifSample",
    sampleStyle: { fontFamily: 'Georgia, Cambria, "Songti SC", serif' },
  },
  {
    id: "mono",
    labelKey: "theme.fontMono",
    hintKey: "theme.fontMonoHint",
    sampleKey: "theme.fontMonoSample",
    sampleStyle: { fontFamily: '"SFMono-Regular", "Cascadia Code", "JetBrains Mono", monospace' },
  },
];

function handleRadioGroupKeyDown<T extends string>(
  event: React.KeyboardEvent<HTMLButtonElement>,
  options: readonly { id: T }[],
  index: number,
  onSelect: (id: T) => void,
) {
  const direction = event.key === "ArrowRight" || event.key === "ArrowDown"
    ? 1
    : event.key === "ArrowLeft" || event.key === "ArrowUp"
      ? -1
      : 0;
  const targetIndex = event.key === "Home"
    ? 0
    : event.key === "End"
      ? options.length - 1
      : direction
        ? (index + direction + options.length) % options.length
        : index;
  if (!direction && event.key !== "Home" && event.key !== "End") return;
  event.preventDefault();
  onSelect(options[targetIndex].id);
  const radios = event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
  radios?.[targetIndex]?.focus();
}

const FONT_SIZES: Array<{
  id: FontSizeId;
  labelKey: "theme.fontSizeSm" | "theme.fontSizeMd" | "theme.fontSizeLg" | "theme.fontSizeXl";
  previewScale: string;
}> = [
  { id: "sm", labelKey: "theme.fontSizeSm", previewScale: "14px" },
  { id: "md", labelKey: "theme.fontSizeMd", previewScale: "16px" },
  { id: "lg", labelKey: "theme.fontSizeLg", previewScale: "18px" },
  { id: "xl", labelKey: "theme.fontSizeXl", previewScale: "20px" },
];

export function ThemePicker() {
  const { theme, setTheme, mode, modePreference, setModePreference, font, setFont, fontSize, setFontSize } = useTheme();
  const { t } = useI18n();

  return (
    <div className="space-y-6">
      {/* Theme selection */}
      <fieldset className="space-y-3">
        <legend className="flex items-center gap-2 text-sm font-semibold text-litera-text">
          <Moon className="h-4 w-4 text-litera-accent" />
          {t("theme.title")}
        </legend>
        <p className="max-w-2xl text-xs leading-relaxed text-litera-mute">{t("theme.description")}</p>
        <AppearanceMode preference={modePreference} onChange={setModePreference} />
        <div className="grid gap-2 md:grid-cols-3" role="radiogroup" aria-label={t("theme.title")}>
          {THEMES.map((option, index) => {
            const selected = theme === option.id;
            return (
              <button
                key={option.id}
                type="button"
                role="radio"
                aria-checked={selected}
                tabIndex={selected ? 0 : -1}
                onClick={() => setTheme(option.id)}
                onKeyDown={(event) => handleRadioGroupKeyDown(event, THEMES, index, setTheme)}
                className={
                  "grid min-h-[76px] grid-cols-[2.75rem_1fr] items-center gap-3 rounded-[var(--litera-radius)] border p-3 text-left transition-[color,background-color,border-color,transform] duration-150 active:scale-[0.985] " +
                  (selected
                    ? "border-litera-accent bg-[var(--litera-selected)]"
                    : "border-litera-border bg-litera-paper hover:border-litera-border-strong")
                }
              >
                <span className="litera-theme-swatch" data-theme={option.id} data-mode={mode} aria-hidden="true">
                  <span />
                  <span />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="flex items-center justify-between gap-2 text-sm font-medium text-litera-text">
                    {t(option.labelKey)}
                    {selected && <Check className="h-4 w-4 shrink-0 text-litera-accent" aria-hidden="true" />}
                  </span>
                  <span className="mt-1 block text-[11px] leading-snug text-litera-mute">{t(option.hintKey)}</span>
                </span>
              </button>
            );
          })}
        </div>
      </fieldset>

      {/* Font Family selection */}
      <fieldset className="space-y-3 border-t border-litera-border/60 pt-5">
        <legend className="flex items-center gap-2 text-sm font-semibold text-litera-text">
          <Type className="h-4 w-4 text-litera-accent" />
          {t("theme.fontTitle")}
        </legend>
        <p className="max-w-2xl text-xs leading-relaxed text-litera-mute">{t("theme.fontDescription")}</p>
        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4" role="radiogroup" aria-label={t("theme.fontTitle")}>
          {FONTS.map((option, index) => {
            const selected = font === option.id;
            return (
              <button
                key={option.id}
                type="button"
                role="radio"
                aria-checked={selected}
                tabIndex={selected ? 0 : -1}
                onClick={() => setFont(option.id)}
                onKeyDown={(event) => handleRadioGroupKeyDown(event, FONTS, index, setFont)}
                className={
                  "group flex flex-col justify-between rounded-[var(--litera-radius)] border p-3 text-left transition-[color,background-color,border-color,transform] duration-150 active:scale-[0.985] " +
                  (selected
                    ? "border-litera-accent bg-litera-accent/15"
                    : "border-litera-border bg-litera-surface hover:border-litera-border-strong hover:bg-litera-surface2 hover:translate-y-[-1px]")
                }
              >
                <div className="flex items-center justify-between gap-1.5">
                  <span className="text-sm font-medium text-litera-text">{t(option.labelKey)}</span>
                  {selected && <Check className="h-3.5 w-3.5 shrink-0 text-litera-accent" aria-hidden="true" />}
                </div>
                <div className="my-2 rounded bg-litera-paper/70 px-2 py-1 text-xs text-litera-text" style={option.sampleStyle}>
                  {t(option.sampleKey)}
                </div>
                <span className="text-[11px] leading-snug text-litera-mute">{t(option.hintKey)}</span>
              </button>
            );
          })}
        </div>
      </fieldset>

      {/* Font Size Scaling */}
      <fieldset className="space-y-3 border-t border-litera-border/60 pt-5">
        <legend className="flex items-center gap-2 text-sm font-semibold text-litera-text">
          <Sparkles className="h-4 w-4 text-litera-accent" />
          {t("theme.fontSizeTitle")}
        </legend>
        <p className="max-w-2xl text-xs leading-relaxed text-litera-mute">{t("theme.fontSizeDescription")}</p>
        <div className="grid gap-2 grid-cols-2 sm:grid-cols-4" role="radiogroup" aria-label={t("theme.fontSizeTitle")}>
          {FONT_SIZES.map((option, index) => {
            const selected = fontSize === option.id;
            return (
              <button
                key={option.id}
                type="button"
                role="radio"
                aria-checked={selected}
                tabIndex={selected ? 0 : -1}
                onClick={() => setFontSize(option.id)}
                onKeyDown={(event) => handleRadioGroupKeyDown(event, FONT_SIZES, index, setFontSize)}
                className={
                  "group flex min-h-[56px] items-center justify-between rounded-[var(--litera-radius)] border px-3.5 py-2.5 text-left transition-[color,background-color,border-color,transform] duration-150 active:scale-[0.985] " +
                  (selected
                    ? "border-litera-accent bg-litera-accent/15"
                    : "border-litera-border bg-litera-surface hover:border-litera-border-strong hover:bg-litera-surface2 hover:translate-y-[-1px]")
                }
              >
                <div>
                  <span className="block text-sm font-medium text-litera-text">{t(option.labelKey)}</span>
                  <span className="text-[11px] text-litera-mute">{option.previewScale}</span>
                </div>
                {selected && <Check className="h-4 w-4 shrink-0 text-litera-accent" aria-hidden="true" />}
              </button>
            );
          })}
        </div>
      </fieldset>
    </div>
  );
}
