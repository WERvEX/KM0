import { ConfigBundle, type ImportSummary, type Language, type Theme } from "@km0/shared";
import { useQueryClient } from "@tanstack/react-query";
import { useSearch } from "@tanstack/react-router";
import { Download, Upload } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Field, Select } from "@/components/ui/field";
import { cn } from "@/lib/cn";
import { useFiles } from "@/lib/files";
import { call, errorMessage } from "@/lib/ipc";
import { useIpcMutation, useIpcQuery } from "@/lib/queries";
import { AgentsTab } from "./AgentsTab";
import { ExecutionTab } from "./ExecutionTab";
import { ModelsTab } from "./ModelsTab";
import { SearchTab } from "./SearchTab";
import { UpdateSection } from "./UpdateSection";

const TABS = ["models", "agents", "execution", "search", "general", "about"] as const;
type Tab = (typeof TABS)[number];

export function SettingsPage() {
  const { t } = useTranslation();
  const search = useSearch({ strict: false }) as { tab?: string };
  const [tab, setTab] = useState<Tab>(() => TABS.find((item) => item === search.tab) ?? "models");
  const tabs = TABS;

  useEffect(() => {
    const next = TABS.find((item) => item === search.tab);
    if (next) setTab(next);
  }, [search.tab]);

  return (
    <div className="relative h-full overflow-y-auto [scrollbar-gutter:stable]">
      <div className="mx-auto max-w-3xl px-8 py-10">
        <h1 className="text-xl font-semibold">{t("settings.title")}</h1>
        <div role="tablist" className="mt-6 mb-6 flex gap-1 border-b border-border">
          {tabs.map((item) => (
            <button
              key={item}
              role="tab"
              type="button"
              aria-selected={tab === item}
              onClick={() => setTab(item)}
              className={cn(
                "-mb-px border-b-2 px-3 py-2 text-sm",
                tab === item ? "border-accent font-medium text-fg" : "border-transparent text-muted hover:text-fg",
              )}
            >
              {t(`settings.tabs.${item}`)}
            </button>
          ))}
        </div>
        {tab === "models" ? (
          <ModelsTab />
        ) : tab === "agents" ? (
          <AgentsTab />
        ) : tab === "execution" ? (
          <ExecutionTab />
        ) : tab === "search" ? (
          <SearchTab />
        ) : tab === "general" ? (
          <GeneralTab />
        ) : (
          <AboutTab />
        )}
      </div>
    </div>
  );
}

function GeneralTab() {
  const { t } = useTranslation();
  const preferences = useIpcQuery("settings.preferences.get");
  const save = useIpcMutation("settings.preferences.set", ["settings.preferences.get"]);
  if (!preferences.data) return null;

  return (
    <div className="flex flex-col gap-6">
      <section className="grid gap-4 rounded-lg border border-border bg-panel p-4 sm:grid-cols-2">
        <Field label={t("settings.general.language")} htmlFor="language">
          <Select
            id="language"
            value={preferences.data.language}
            onChange={(event) => save.mutate({ language: event.target.value as Language })}
          >
            <option value="system">{t("settings.general.languageSystem")}</option>
            <option value="zh-CN">简体中文</option>
            <option value="en">English</option>
          </Select>
        </Field>
        <Field label={t("settings.general.theme")} htmlFor="theme">
          <Select
            id="theme"
            value={preferences.data.theme}
            onChange={(event) => save.mutate({ theme: event.target.value as Theme })}
          >
            <option value="system">{t("settings.general.themeSystem")}</option>
            <option value="light">{t("settings.general.themeLight")}</option>
            <option value="dark">{t("settings.general.themeDark")}</option>
          </Select>
        </Field>
      </section>
      <ConfigSection />
    </div>
  );
}

/** Export everything in Settings to a JSON file, or merge one in. */
function ConfigSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const files = useFiles();
  const [includeSecrets, setIncludeSecrets] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);

  const exportConfig = async () => {
    setBusy(true);
    setMessage(null);
    try {
      const bundle = await call("settings.export", { includeSecrets });
      await files.saveFile({
        title: t("settings.general.config.export"),
        defaultName: `km0-config-${bundle.exportedAt.slice(0, 10)}.json`,
        content: `${JSON.stringify(bundle, null, 2)}\n`,
        mimeType: "application/json",
        memoryKey: "config",
      });
    } catch (error) {
      setMessage({ ok: false, text: errorMessage(error) });
    } finally {
      setBusy(false);
    }
  };

  const importConfig = async () => {
    setBusy(true);
    setMessage(null);
    try {
      const file = await files.openFile({
        title: t("settings.general.config.import"),
        extensions: ["json"],
        memoryKey: "config",
      });
      if (!file) return;
      let parsed: unknown;
      try {
        parsed = JSON.parse(file.text);
      } catch {
        parsed = null;
      }
      const bundle = ConfigBundle.safeParse(parsed);
      if (!bundle.success) {
        setMessage({ ok: false, text: t("settings.general.config.invalid") });
        return;
      }
      const summary: ImportSummary = await call("settings.import", bundle.data);
      await queryClient.invalidateQueries();
      const disabled =
        summary.localServersDisabled > 0
          ? ` ${t("settings.general.config.localDisabled", { count: summary.localServersDisabled })}`
          : "";
      const skippedExec =
        summary.executionCommandsSkipped > 0
          ? ` ${t("settings.general.config.executionCommandsSkipped", { count: summary.executionCommandsSkipped })}`
          : "";
      setMessage({ ok: true, text: `${t("settings.general.config.imported", summary)}${disabled}${skippedExec}` });
    } catch (error) {
      setMessage({ ok: false, text: errorMessage(error) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="flex flex-col gap-3 rounded-lg border border-border bg-panel p-4">
      <h2 className="text-sm font-semibold">{t("settings.general.config.title")}</h2>
      <p className="text-sm text-muted">{t("settings.general.config.body")}</p>
      <label className="flex w-fit items-center gap-2 text-sm">
        <input type="checkbox" checked={includeSecrets} onChange={(event) => setIncludeSecrets(event.target.checked)} />
        {t("settings.general.config.includeSecrets")}
      </label>
      {includeSecrets ? (
        <p className="text-xs text-warning">{t("settings.general.config.includeSecretsHint")}</p>
      ) : null}
      <div className="flex gap-2">
        <Button size="sm" onClick={() => void exportConfig()} disabled={busy}>
          <Download />
          {t("settings.general.config.export")}
        </Button>
        <Button size="sm" onClick={() => void importConfig()} disabled={busy}>
          <Upload />
          {t("settings.general.config.import")}
        </Button>
      </div>
      {message ? (
        <p role="status" className={`text-sm ${message.ok ? "text-success" : "text-danger"}`}>
          {message.text}
        </p>
      ) : null}
    </section>
  );
}

function AboutTab() {
  const { t } = useTranslation();
  const info = useIpcQuery("app.info");
  if (!info.data) return null;
  const rows: [string, string][] = [
    [t("settings.about.version"), `${info.data.name} ${info.data.version} (${info.data.platform})`],
    [t("settings.about.dataDir"), info.data.dataDir],
    [
      t("settings.about.secureStorage"),
      info.data.secureStorage ? t("settings.about.secureOn") : t("settings.about.secureOff"),
    ],
  ];
  return (
    <div className="flex flex-col gap-6">
      <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-3 text-sm">
        {rows.map(([label, value]) => (
          <div key={label} className="contents">
            <dt className="text-muted">{label}</dt>
            <dd className="break-all">{value}</dd>
          </div>
        ))}
      </dl>
      <UpdateSection />
    </div>
  );
}
