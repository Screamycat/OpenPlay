import React, { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "../utils/ipc";
import { AlertCircle, CheckCircle2, ChevronDown, Loader2, X } from "lucide-react";

export interface BackgroundTaskPayload {
  id: string;
  title: string;
  detail?: string | null;
  current?: number | null;
  total?: number | null;
  status: "running" | "completed" | "error";
}

interface TrackedTask extends BackgroundTaskPayload {
  updatedAt: number;
}

interface BackgroundTaskPillProps {
  isConsoleMode?: boolean;
  onOpenLogs?: () => void;
}

export const BackgroundTaskPill: React.FC<BackgroundTaskPillProps> = ({
  isConsoleMode = false,
  onOpenLogs,
}) => {
  const [tasks, setTasks] = useState<Record<string, TrackedTask>>({});
  const [isExpanded, setIsExpanded] = useState(false);
  const timersRef = useRef<Map<string, number>>(new Map());
  const containerRef = useRef<HTMLDivElement>(null);

  const scheduleRemove = (id: string, delayMs: number) => {
    const existing = timersRef.current.get(id);
    if (existing !== undefined) {
      window.clearTimeout(existing);
    }
    const timer = window.setTimeout(() => {
      timersRef.current.delete(id);
      setTasks((prev) => {
        if (!(id in prev)) return prev;
        const next = { ...prev };
        delete next[id];
        return next;
      });
    }, delayMs);
    timersRef.current.set(id, timer);
  };

  const upsertTask = (payload: BackgroundTaskPayload) => {
    if (!payload || !payload.id) return;
    const existingTimer = timersRef.current.get(payload.id);
    if (existingTimer !== undefined) {
      window.clearTimeout(existingTimer);
      timersRef.current.delete(payload.id);
    }

    setTasks((prev) => ({
      ...prev,
      [payload.id]: {
        ...payload,
        updatedAt: Date.now(),
      },
    }));

    if (payload.status === "completed") {
      scheduleRemove(payload.id, 2400);
    } else if (payload.status === "error") {
      scheduleRemove(payload.id, 5500);
    }
  };

  const dismissTask = (id: string) => {
    const existing = timersRef.current.get(id);
    if (existing !== undefined) {
      window.clearTimeout(existing);
      timersRef.current.delete(id);
    }
    setTasks((prev) => {
      if (!(id in prev)) return prev;
      const next = { ...prev };
      delete next[id];
      return next;
    });
  };

  useEffect(() => {
    let unlistenUnified: (() => void) | null = null;
    let unlistenFullRefresh: (() => void) | null = null;
    let unlistenUpdate: (() => void) | null = null;

    listen<BackgroundTaskPayload>("background-task-progress", (event) => {
      if (event.payload) {
        upsertTask(event.payload);
      }
    })
      .then((fn) => {
        unlistenUnified = fn;
      })
      .catch(() => {});

    listen<{ phase: string; current: number; total: number; message: string }>(
      "full-refresh-progress",
      (event) => {
        const p = event.payload;
        if (!p) return;
        const isDone = p.phase === "completed";
        const isError = p.phase === "error";
        upsertTask({
          id: "full_refresh",
          title: isDone ? "Refresh Complete" : "Full Refresh",
          detail: p.message || null,
          current: p.current,
          total: p.total,
          status: isError ? "error" : isDone ? "completed" : "running",
        });
      }
    )
      .then((fn) => {
        unlistenFullRefresh = fn;
      })
      .catch(() => {});

    listen<{ percentage?: number; percent?: number; message?: string }>("app-update-progress", (event) => {
      const p = event.payload;
      const rawPct = typeof p?.percentage === "number" ? p.percentage : p?.percent;
      if (typeof rawPct !== "number") return;
      const pct = Math.max(0, Math.min(100, Math.round(rawPct)));
      upsertTask({
        id: "app_update",
        title: pct >= 100 ? "Update Ready" : "Downloading Update",
        detail: p?.message || null,
        current: pct,
        total: 100,
        status: pct >= 100 ? "completed" : "running",
      });
    })
      .then((fn) => {
        unlistenUpdate = fn;
      })
      .catch(() => {});

    return () => {
      unlistenUnified?.();
      unlistenFullRefresh?.();
      unlistenUpdate?.();
      for (const timer of timersRef.current.values()) {
        window.clearTimeout(timer);
      }
      timersRef.current.clear();
    };
  }, []);

  // Close queue popover on outside click
  useEffect(() => {
    if (!isExpanded) return;
    const onDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setIsExpanded(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [isExpanded]);

  const orderedTasks = useMemo(() => {
    const list = Object.values(tasks);
    return list.sort((a, b) => {
      const rank = (s: TrackedTask["status"]) => (s === "running" ? 0 : s === "error" ? 1 : 2);
      const diff = rank(a.status) - rank(b.status);
      if (diff !== 0) return diff;
      return b.updatedAt - a.updatedAt;
    });
  }, [tasks]);

  useEffect(() => {
    if (orderedTasks.length <= 1 && isExpanded) {
      setIsExpanded(false);
    }
  }, [orderedTasks.length, isExpanded]);

  if (orderedTasks.length === 0) return null;

  const primary = orderedTasks[0];
  const extraCount = orderedTasks.length - 1;

  const computePercent = (t: TrackedTask): number | null => {
    if (t.status === "completed") return 100;
    if (typeof t.total === "number" && t.total > 0 && typeof t.current === "number") {
      return Math.max(0, Math.min(100, Math.round((t.current / t.total) * 100)));
    }
    return null;
  };

  const primaryPercent = computePercent(primary);
  const isDeterminate = primaryPercent !== null;

  const formatSecondary = (t: TrackedTask): string | null => {
    if (t.detail && t.detail.trim().length > 0) return t.detail.trim();
    if (
      t.status === "running" &&
      typeof t.total === "number" &&
      t.total > 0 &&
      typeof t.current === "number"
    ) {
      return `${t.current} / ${t.total}`;
    }
    return null;
  };

  const primaryDetail = formatSecondary(primary);

  return (
    <div
      ref={containerRef}
      data-gamepad-ignore-subtree="true"
      className={`fixed left-1/2 -translate-x-1/2 z-[65] pointer-events-none flex flex-col items-center select-none ${
        isConsoleMode
          ? "top-[46px] lg:top-[64px]"
          : "top-[48px] lg:top-[60px]"
      }`}
    >
      {/* Sleek Translucent Pill with Hairline Bottom Progress Track */}
      <button
        type="button"
        onClick={() => {
          if (extraCount > 0 && primary.status !== "error") {
            setIsExpanded((v) => !v);
          } else if (onOpenLogs) {
            setIsExpanded(false);
            onOpenLogs();
            if (primary.status === "error" || primary.status === "completed") {
              dismissTask(primary.id);
            }
          } else if (primary.status === "error" || primary.status === "completed") {
            dismissTask(primary.id);
          }
        }}
        title={
          extraCount > 0 && primary.status !== "error"
            ? "Click to view active background tasks"
            : onOpenLogs
            ? `${primary.title}${primaryDetail ? `: ${primaryDetail}` : ""} — Click to view logs`
            : primaryDetail
            ? `${primary.title}: ${primaryDetail}`
            : primary.title
        }
        className={`pointer-events-auto relative overflow-hidden flex items-center gap-2 px-3 py-1.5 rounded-full border backdrop-blur-xl shadow-[0_8px_28px_rgba(0,0,0,0.55)] transition-all duration-200 max-w-[88vw] sm:max-w-[380px] ${
          primary.status === "error"
            ? "bg-[#1a0d12]/95 border-rose-500/40 cursor-pointer"
            : primary.status === "completed"
            ? "bg-[#0c1614]/92 border-emerald-500/35 cursor-pointer"
            : "bg-[#0d1018]/92 border-white/15"
        } ${extraCount > 0 || onOpenLogs ? "cursor-pointer hover:border-white/30" : ""}`}
      >
        {/* Status Icon */}
        {primary.status === "running" ? (
          <Loader2 className="w-3.5 h-3.5 theme-accent-text animate-spin shrink-0" />
        ) : primary.status === "completed" ? (
          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
        ) : (
          <AlertCircle className="w-3.5 h-3.5 text-rose-400 shrink-0" />
        )}

        {/* Title + Optional Detail */}
        <div className="flex items-center gap-1.5 min-w-0 text-[11px] leading-none">
          <span className="font-semibold text-white/95 whitespace-nowrap shrink-0">
            {primary.title}
          </span>
          {primaryDetail && (
            <span className="text-white/55 truncate max-w-[140px] sm:max-w-[180px]">
              · {primaryDetail}
            </span>
          )}
        </div>

        {/* Determinate Percentage */}
        {primary.status === "running" && isDeterminate && (
          <span className="text-[10px] font-mono font-bold text-white/75 tabular-nums shrink-0">
            {primaryPercent}%
          </span>
        )}

        {/* Concurrent Tasks Counter Badge */}
        {extraCount > 0 && (
          <span className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full bg-white/12 text-[10px] font-bold text-white/90 shrink-0">
            +{extraCount}
            <ChevronDown
              className={`w-2.5 h-2.5 transition-transform ${isExpanded ? "rotate-180" : ""}`}
            />
          </span>
        )}

        {/* Hairline Progress Track along Bottom Edge */}
        <div className="absolute inset-x-0 bottom-0 h-[2px] bg-white/10 overflow-hidden">
          {primary.status === "error" ? (
            <div className="h-full w-full bg-rose-500/85" />
          ) : primary.status === "completed" ? (
            <div className="h-full w-full bg-emerald-400/90 transition-all duration-300" />
          ) : isDeterminate ? (
            <div
              className="h-full theme-accent-bg transition-all duration-300"
              style={{ width: `${primaryPercent}%` }}
            />
          ) : (
            <div className="h-full w-2/5 theme-accent-bg bg-task-indeterminate rounded-full" />
          )}
        </div>
      </button>

      {/* Expandable Multi-Task Queue Popover */}
      {isExpanded && orderedTasks.length > 1 && (
        <div className="pointer-events-auto mt-1.5 w-[290px] sm:w-[330px] rounded-2xl bg-[#0d1018]/95 border border-white/15 backdrop-blur-2xl shadow-2xl p-2 space-y-1.5 animate-in fade-in slide-in-from-top-1 duration-150">
          {orderedTasks.map((task) => {
            const pct = computePercent(task);
            const detail = formatSecondary(task);
            return (
              <div
                key={task.id}
                onClick={() => {
                  if (task.status === "error" && onOpenLogs) {
                    setIsExpanded(false);
                    onOpenLogs();
                  }
                }}
                className={`relative overflow-hidden rounded-xl bg-white/[0.04] border border-white/8 px-2.5 py-2 ${
                  task.status === "error" && onOpenLogs ? "cursor-pointer hover:border-rose-500/40" : ""
                }`}
              >
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <div className="flex items-center gap-1.5 min-w-0">
                    {task.status === "running" ? (
                      <Loader2 className="w-3 h-3 theme-accent-text animate-spin shrink-0" />
                    ) : task.status === "completed" ? (
                      <CheckCircle2 className="w-3 h-3 text-emerald-400 shrink-0" />
                    ) : (
                      <AlertCircle className="w-3 h-3 text-rose-400 shrink-0" />
                    )}
                    <span className="font-semibold text-white/90 truncate">{task.title}</span>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {task.status === "running" && pct !== null && (
                      <span className="text-[10px] font-mono text-white/65 tabular-nums">
                        {pct}%
                      </span>
                    )}
                    {task.status !== "running" && (
                      <button
                        type="button"
                        onClick={() => dismissTask(task.id)}
                        className="text-white/40 hover:text-white cursor-pointer"
                        title="Dismiss"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                </div>
                {detail && (
                  <div className="text-[10px] text-white/50 truncate mt-0.5 pl-[18px]">
                    {detail}
                  </div>
                )}
                <div className="mt-1.5 h-[2px] w-full rounded-full bg-white/10 overflow-hidden">
                  {task.status === "error" ? (
                    <div className="h-full w-full bg-rose-500/80" />
                  ) : task.status === "completed" ? (
                    <div className="h-full w-full bg-emerald-400/85" />
                  ) : pct !== null ? (
                    <div
                      className="h-full theme-accent-bg transition-all duration-300"
                      style={{ width: `${pct}%` }}
                    />
                  ) : (
                    <div className="h-full w-2/5 theme-accent-bg bg-task-indeterminate rounded-full" />
                  )}
                </div>
              </div>
            );
          })}
          {onOpenLogs && (
            <button
              type="button"
              onClick={() => {
                setIsExpanded(false);
                onOpenLogs();
              }}
              className="w-full py-1.5 rounded-lg text-[10px] font-semibold text-white/55 hover:text-white hover:bg-white/[0.06] transition-colors cursor-pointer text-center"
            >
              View Activity & Error Logs
            </button>
          )}
        </div>
      )}
    </div>
  );
};
