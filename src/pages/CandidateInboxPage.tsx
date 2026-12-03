import { useMemo, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { useFlipList } from "@/hooks/useFlipList";
import {
  Archive,
  ClipboardCopy,
  DownloadCloud,
  ExternalLink,
  ListPlus,
  Spinner,
  Star,
  Trash2,
  XCircle,
} from "@/components/icons";
import {
  api,
  type ArxivDraft,
  type CandidatePaper,
  type CandidateStatus,
  type Paper,
} from "@/lib/api";
import { extractSourceIdentifier } from "@/lib/identifier";
import { useT } from "@/i18n/I18nProvider";
import { PageEmptyState } from "@/components/PageEmptyState";
import { PageHeader } from "@/components/PageHeader";
import { PageToolbar } from "@/components/PageToolbar";
import { CandidateStatusPill } from "@/components/candidates/CandidateStatusPill";
import {
  duplicateStatusFromError,
  importJobId,
  pdfStatusFromPaper,
  subtitleFromDraft,
  titleFromDraft,
  upsertImportJob,
  type ImportJobStatus,
  type ImportJobStepStatus,
} from "./import/importJobs";

export function CandidateInboxPage() {
  const t = useT();
  const [selected, setSelected] = useState<ReadonlySet<number>>(new Set());
  const { data, isLoading } = useQuery({
    queryKey: ["candidates", "list"],
    queryFn: () => api.candidatesList(false),
  });
  const listRef = useRef<HTMLUListElement>(null);
  const selectedCandidates = useMemo(
    () => (data ?? []).filter((candidate) => selected.has(candidate.id)),
    [data, selected]
  );
  useFlipList(listRef, (data ?? []).map((c) => c.id).join(","), { animateInsert: false });

  function toggleCandidate(id: number, checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  return (
    <section className="h-full flex flex-col overflow-hidden">
      <PageHeader
        icon={<Archive />}
        title={t("candidate.title")}
        subtitle={t("candidate.subtitle")}
      />
      {data && data.length > 0 && (
        <CandidateBatchToolbar
          candidates={selectedCandidates}
          onClear={() => setSelected(new Set())}
        />
      )}
      <div className="flex-1 overflow-auto">
        {isLoading ? (
          <div className="h-full grid place-items-center text-litera-mute">
            <Spinner className="h-5 w-5 animate-spin" />
          </div>
        ) : data && data.length > 0 ? (
          <ul ref={listRef} className="divide-y divide-litera-line">
            {data.map((candidate) => (
              <CandidateRow
                key={candidate.id}
                candidate={candidate}
                selected={selected.has(candidate.id)}
                onSelectedChange={(checked) =>
                  toggleCandidate(candidate.id, checked)
                }
              />
            ))}
          </ul>
        ) : (
          <div className="grid h-full place-items-center">
            <PageEmptyState icon={<ClipboardCopy className="h-7 w-7" />} title={t("candidate.empty")} />
          </div>
        )}
      </div>
    </section>
  );
}

function CandidateBatchToolbar({
  candidates,
  onClear,
}: {
  candidates: CandidatePaper[];
  onClear: () => void;
}) {
  const t = useT();
  const qc = useQueryClient();
  const batch = useMutation({
    mutationFn: (action: BatchAction) => runBatchAction(action, candidates),
    onSuccess: () => {
      onClear();
      qc.invalidateQueries({ queryKey: ["candidates"] });
      qc.invalidateQueries({ queryKey: ["papers"] });
      qc.invalidateQueries({ queryKey: ["imported-arxiv-ids"] });
    },
  });
  const disabled = candidates.length === 0 || batch.isPending;

  return (
    <PageToolbar className="text-xs">
      <span className="text-litera-mute">
        {t("candidate.selected", { count: candidates.length })}
      </span>
      <button
        onClick={() => batch.mutate("shortlisted")}
        disabled={disabled}
        className="litera-btn text-xs disabled:opacity-50"
      >
        <Star className="h-3.5 w-3.5" />
        {t("candidate.batchShortlist")}
      </button>
      <button
        onClick={() => batch.mutate("queued")}
        disabled={disabled}
        className="litera-btn text-xs disabled:opacity-50"
      >
        <ListPlus className="h-3.5 w-3.5" />
        {t("candidate.batchQueue")}
      </button>
      <button
        onClick={() => batch.mutate("imported")}
        disabled={disabled}
        className="litera-btn text-xs disabled:opacity-50"
      >
        {batch.isPending ? (
          <Spinner className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <DownloadCloud className="h-3.5 w-3.5" />
        )}
        {t("candidate.batchImport")}
      </button>
      <button
        onClick={() => batch.mutate("ignored")}
        disabled={disabled}
        className="litera-btn text-xs disabled:opacity-50"
      >
        <Trash2 className="h-3.5 w-3.5" />
        {t("candidate.batchIgnore")}
      </button>
      {candidates.length > 0 && (
        <button
          onClick={onClear}
          className="text-litera-mute hover:text-litera-text px-1"
        >
          {t("common.cancel")}
        </button>
      )}
      {batch.error && (
        <div className="w-full text-litera-error">
          <XCircle className="mr-1 h-3.5 w-3.5 align-text-bottom" />{(batch.error as Error).message}
        </div>
      )}
    </PageToolbar>
  );
}

function CandidateRow({
  candidate,
  selected,
  onSelectedChange,
}: {
  candidate: CandidatePaper;
  selected: boolean;
  onSelectedChange: (checked: boolean) => void;
}) {
  const t = useT();
  const qc = useQueryClient();
  const status = useMutation({
    mutationFn: (next: CandidateStatus) =>
      api.candidateSetStatus(candidate.id, next),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["candidates"] }),
  });
  const importHref = importUrl(candidate);

  return (
    <li data-flip-key={String(candidate.id)} className="border-b border-litera-border/70 px-5 py-3.5 transition-colors hover:bg-litera-surface/70">
      <div className="flex items-start gap-3">
        <input
          type="checkbox"
          checked={selected}
          onChange={(event) => onSelectedChange(event.target.checked)}
          className="mt-1 h-4 w-4 accent-litera-accent"
          aria-label={t("candidate.select")}
        />
        <CandidateStatusPill status={candidate.status} />
        <div className="min-w-0 flex-1">
          <div className="font-medium text-litera-text leading-snug">
            {candidate.title}
          </div>
          <div className="text-xs text-litera-mute mt-1 flex items-center gap-2 flex-wrap">
            {candidate.authors.length > 0 && (
              <span className="truncate max-w-[440px]">
                {candidate.authors.slice(0, 3).join(", ")}
                {candidate.authors.length > 3 ? " et al." : ""}
              </span>
            )}
            {candidate.year && <span>· {candidate.year}</span>}
            <span>· {candidate.source_type}</span>
            {candidate.doi && (
              <span className="font-mono">· doi:{candidate.doi}</span>
            )}
            {candidate.arxiv_id && (
              <span className="font-mono">· arXiv:{candidate.arxiv_id}</span>
            )}
          </div>
          {candidate.abstract_text && (
            <p className="text-xs text-litera-text/70 mt-2 line-clamp-2 leading-relaxed">
              {candidate.abstract_text}
            </p>
          )}
          {status.error && (
            <div className="mt-1.5 text-xs text-litera-error">
              <XCircle className="mr-1 h-3.5 w-3.5 align-text-bottom" />{(status.error as Error).message}
            </div>
          )}
        </div>
        <div className="shrink-0 flex items-center gap-1.5">
          <button
            onClick={() => status.mutate("shortlisted")}
            disabled={status.isPending}
            className="litera-btn text-xs disabled:opacity-50"
          >
            <Star className="h-3.5 w-3.5" />
            {t("candidate.shortlist")}
          </button>
          <button
            onClick={() => status.mutate("queued")}
            disabled={status.isPending}
            className="litera-btn text-xs disabled:opacity-50"
          >
            <ListPlus className="h-3.5 w-3.5" />
            {t("candidate.queue")}
          </button>
          <Link to={importHref} className="litera-btn-primary text-xs">
            <ExternalLink className="h-3.5 w-3.5" />
            {t("common.import")}
          </Link>
          <button
            onClick={() => status.mutate("ignored")}
            disabled={status.isPending}
            className="p-1.5 rounded text-litera-mute hover:text-litera-error hover:bg-litera-error/10 disabled:opacity-50"
            title={t("candidate.ignore")}
          >
            {status.isPending ? (
              <Spinner className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Trash2 className="h-3.5 w-3.5" />
            )}
          </button>
        </div>
      </div>
    </li>
  );
}

type BatchAction = "shortlisted" | "queued" | "ignored" | "imported";

async function runBatchAction(
  action: BatchAction,
  candidates: CandidatePaper[]
) {
  if (candidates.length === 0) return;
  if (action !== "imported") {
    await Promise.all(
      candidates.map((candidate) =>
        api.candidateSetStatus(candidate.id, action)
      )
    );
    return;
  }
  const job = await api.jobCreate({
    kind: "candidate_batch_import",
    scope: "candidate_inbox",
    title: `Import ${candidates.length} candidates`,
    details: { candidate_ids: candidates.map((candidate) => candidate.id) },
    max_attempts: 1,
  });
  await api.jobStart(job.id);
  await api.jobUpdateProgress(job.id, 0, candidates.length);

  try {
    for (const [index, candidate] of candidates.entries()) {
      await importCandidate(candidate, api);
      await api.jobUpdateProgress(job.id, index + 1, candidates.length);
    }
    await api.jobSucceed(job.id);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    await api.jobFail(job.id, message);
    throw error;
  }
}

export type CandidateImportApi = {
  arxivAddWithPdf: (arxivId: string) => Promise<Paper>;
  importDoi: (doi: string) => Promise<Paper>;
  arxivAddDraft: (draft: ArxivDraft) => Promise<Paper>;
  candidateSetStatus: (id: number, status: CandidateStatus) => Promise<void>;
};

export async function importCandidate(
  candidate: CandidatePaper,
  candidateApi: CandidateImportApi
) {
  markCandidateImportJob(candidate, {
    status: "running",
    metadataStatus: "completed",
    pdfStatus: "running",
    duplicateStatus: "checking",
  });

  try {
    const paper = await importCandidatePaper(candidate, candidateApi);
    await candidateApi.candidateSetStatus(candidate.id, "imported");
    markCandidateImportJob(candidate, {
      status: "completed",
      metadataStatus: "completed",
      pdfStatus: pdfStatusFromPaper(paper),
      duplicateStatus: "clear",
      paper,
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    markCandidateImportJob(candidate, {
      status: "failed",
      metadataStatus: candidate.title.trim() ? "completed" : "failed",
      pdfStatus: "failed",
      duplicateStatus: duplicateStatusFromError(message),
      error: message,
    });
    throw error;
  }
}

async function importCandidatePaper(
  candidate: CandidatePaper,
  candidateApi: CandidateImportApi
): Promise<Paper> {
  const sourceIds = candidate.source_url
    ? extractSourceIdentifier(candidate.source_url)
    : null;
  const arxivId = candidate.arxiv_id ?? sourceIds?.arxivId ?? null;
  if (arxivId) return candidateApi.arxivAddWithPdf(arxivId);

  const doi = candidate.doi ?? sourceIds?.doi ?? null;
  if (doi) return candidateApi.importDoi(doi);

  const draft = candidateToDraft(candidate);
  if (!draft.title.trim()) {
    throw new Error(
      `Cannot import candidate ${candidate.id}: missing title, arXiv ID, and DOI.`
    );
  }
  return candidateApi.arxivAddDraft(draft);
}

function candidateToDraft(candidate: CandidatePaper): ArxivDraft {
  return {
    title: candidate.title,
    authors: candidate.authors,
    year: candidate.year,
    venue: candidate.venue,
    doi: candidate.doi,
    arxiv_id: candidate.arxiv_id,
    abstract_text: candidate.abstract_text,
  };
}

function markCandidateImportJob(
  candidate: CandidatePaper,
  update: CandidateImportJobUpdate
) {
  const draft = candidateToDraft(candidate);
  upsertImportJob({
    id: importJobId("candidate", String(candidate.id)),
    source: "candidate",
    title: update.paper?.title ?? titleFromDraft(draft, candidate.title),
    subtitle: subtitleFromDraft(draft) ?? candidate.source_url ?? undefined,
    status: update.status,
    metadataStatus: update.metadataStatus,
    pdfStatus: update.pdfStatus,
    duplicateStatus: update.duplicateStatus,
    evidence: candidate.source_url ?? undefined,
    error: update.error,
    paperId: update.paper?.id,
    candidateId: candidate.id,
  });
}

type CandidateImportJobUpdate = {
  status: ImportJobStatus;
  metadataStatus: ImportJobStepStatus;
  pdfStatus: ImportJobStepStatus;
  duplicateStatus: ImportJobStepStatus;
  paper?: Paper;
  error?: string;
};

function importUrl(candidate: CandidatePaper) {
  const params = new URLSearchParams({ title: candidate.title });
  params.set("candidateId", String(candidate.id));
  const link =
    candidate.source_url ?? candidate.doi ?? candidate.arxiv_id ?? "";
  if (link) params.set("link", link);
  return `/import?${params.toString()}`;
}
