"use client";

import type { QualitySettings } from "@vibe/shared";
import { Button } from "@vibe/ui/components/button";
import { cn } from "@vibe/ui/lib/utils";
import { CheckIcon, ChevronDownIcon } from "lucide-react";
import { useState } from "react";
import { QUALITY_CHOICES, matchQualityChoice } from "@/lib/quality-choices";
import { QualityPicker } from "./quality-picker";

interface QualityChoiceProps {
  value: QualitySettings;
  onChange: (value: QualitySettings) => void;
  /** Number of viewers, for the upload estimate in More options. */
  viewers: number;
  disabled?: boolean;
}

/**
 * Video quality in three plain choices. The detailed controls (resolution, frame rate,
 * bitrate, codec) are one click away under More options.
 */
export function QualityChoice({ value, onChange, viewers, disabled }: QualityChoiceProps) {
  const current = matchQualityChoice(value);
  // Custom settings start expanded, so it's clear what's in use.
  const [advanced, setAdvanced] = useState(current === null);

  return (
    <div className="flex flex-col gap-3" data-testid="quality-choice">
      <div role="group" aria-label="Video quality" className="grid grid-cols-3 gap-2">
        {QUALITY_CHOICES.map((choice) => {
          const selected = current === choice.id;
          return (
            <button
              key={choice.id}
              type="button"
              aria-pressed={selected}
              disabled={disabled}
              onClick={() => onChange(choice.settings)}
              data-testid={`quality-choice-${choice.id}`}
              className={cn(
                "relative flex flex-col items-start gap-0.5 rounded-xl bg-foreground/[0.04] p-3 text-left ring-1 ring-transparent transition-colors duration-200 outline-none ring-inset hover:bg-foreground/[0.07] focus-visible:ring-[3px] focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-50",
                selected && "bg-primary/10 ring-primary hover:bg-primary/15",
              )}
            >
              <span className="flex w-full items-center justify-between gap-1 text-sm font-medium">
                {choice.label}
                {selected && <CheckIcon className="size-3.5 text-primary" aria-hidden="true" />}
              </span>
              <span className="text-[11px] leading-snug text-muted-foreground sm:text-xs">
                {choice.hint}
              </span>
            </button>
          );
        })}
      </div>
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs text-muted-foreground">
          {current === null ? "Using your own settings." : "Quality adapts to your connection."}
        </span>
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={advanced}
          onClick={() => setAdvanced((open) => !open)}
          data-testid="quality-advanced"
        >
          More options
          <ChevronDownIcon className={cn("transition-transform", advanced && "rotate-180")} />
        </Button>
      </div>
      {advanced && (
        <div className="rounded-xl bg-foreground/[0.03] p-4 duration-200 animate-in fade-in slide-in-from-top-1">
          <QualityPicker value={value} onChange={onChange} viewers={viewers} disabled={disabled} />
        </div>
      )}
    </div>
  );
}
