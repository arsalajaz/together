"use client";

import { Button } from "@vibe/ui/components/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@vibe/ui/components/dropdown-menu";
import {
  ExpandIcon,
  EyeOffIcon,
  LayoutDashboardIcon,
  LayoutGridIcon,
  PanelBottomIcon,
  PanelLeftIcon,
  PanelRightIcon,
  PanelTopIcon,
  PictureInPicture2Icon,
  PinOffIcon,
  SparklesIcon,
  SquareUserRoundIcon,
  UsersIcon,
  type LucideIcon,
} from "lucide-react";
import {
  CALL_LAYOUTS,
  SELF_VIEWS,
  STRIP_PLACEMENTS,
  type CallLayoutMode,
  type SelfView,
  type StripPlacement,
} from "@/lib/call-layout";
import { useCallStore } from "@/stores/call-store";
import { usePreferencesStore } from "@/stores/preferences-store";
import { Hint } from "./hint";

interface Option<T extends string> {
  value: T;
  label: string;
  hint?: string;
  icon: LucideIcon;
}

const LAYOUTS: Option<CallLayoutMode>[] = [
  { value: "auto", label: "Auto", hint: "Picks for you", icon: SparklesIcon },
  { value: "spotlight", label: "Spotlight", hint: "Who’s talking", icon: SquareUserRoundIcon },
  { value: "grid", label: "Grid", hint: "Everyone equal", icon: LayoutGridIcon },
];

const PLACEMENTS: Option<StripPlacement>[] = [
  { value: "right", label: "Right", icon: PanelRightIcon },
  { value: "left", label: "Left", icon: PanelLeftIcon },
  { value: "top", label: "Top", icon: PanelTopIcon },
  { value: "bottom", label: "Bottom", icon: PanelBottomIcon },
  { value: "hidden", label: "Hidden", icon: EyeOffIcon },
];

const SELF_VIEW_OPTIONS: Option<SelfView>[] = [
  { value: "floating", label: "Floating", hint: "In a corner", icon: PictureInPicture2Icon },
  { value: "tile", label: "With the others", icon: UsersIcon },
  { value: "hidden", label: "Hidden", hint: "Others still see you", icon: EyeOffIcon },
];

function choose<T extends string>(options: readonly T[], value: string): T | undefined {
  return options.find((option) => option === value);
}

/**
 * Layout, where the strip goes, how you see yourself, and whether the camera shown big fills the
 * screen. Choices are remembered.
 */
export function LayoutMenu() {
  const layout = usePreferencesStore((s) => s.callLayout);
  const placement = usePreferencesStore((s) => s.callStripPlacement);
  const selfView = usePreferencesStore((s) => s.callSelfView);
  const fillScreen = usePreferencesStore((s) => s.callFillScreen);
  const updatePrefs = usePreferencesStore((s) => s.update);
  const pinned = useCallStore((s) => s.pinned);
  const setCall = useCallStore((s) => s.set);

  return (
    <DropdownMenu>
      <Hint label="Layout">
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label="Change layout"
            data-testid="call-layout"
          >
            <LayoutDashboardIcon />
          </Button>
        </DropdownMenuTrigger>
      </Hint>
      <DropdownMenuContent
        side="top"
        className="max-h-(--radix-dropdown-menu-content-available-height) w-64 overflow-y-auto"
      >
        <OptionGroup
          label="Layout"
          options={LAYOUTS}
          value={layout}
          testIdPrefix="layout"
          onChange={(value) => {
            const callLayout = choose(CALL_LAYOUTS, value);
            if (callLayout) updatePrefs({ callLayout });
          }}
        />
        <DropdownMenuSeparator />
        <OptionGroup
          label="Tile strip"
          options={PLACEMENTS}
          value={placement}
          testIdPrefix="placement"
          onChange={(value) => {
            const callStripPlacement = choose(STRIP_PLACEMENTS, value);
            if (callStripPlacement) updatePrefs({ callStripPlacement });
          }}
        />
        <DropdownMenuSeparator />
        <OptionGroup
          label="Your video"
          options={SELF_VIEW_OPTIONS}
          value={selfView}
          testIdPrefix="self"
          onChange={(value) => {
            const callSelfView = choose(SELF_VIEWS, value);
            if (callSelfView) updatePrefs({ callSelfView });
          }}
        />
        <DropdownMenuSeparator />
        <DropdownMenuLabel>Cameras</DropdownMenuLabel>
        <DropdownMenuCheckboxItem
          checked={fillScreen}
          onCheckedChange={(checked) => updatePrefs({ callFillScreen: checked === true })}
          // Stays open, like the choices above.
          onSelect={(event) => event.preventDefault()}
          data-testid="layout-fill"
        >
          <ExpandIcon className="text-muted-foreground" />
          <span className="flex flex-col">
            Fill the screen
            <span className="text-xs text-muted-foreground">Crops the edges of cameras</span>
          </span>
        </DropdownMenuCheckboxItem>
        {pinned && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={() => setCall({ pinned: null })} data-testid="layout-unpin">
              <PinOffIcon /> Unpin
            </DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function OptionGroup<T extends string>({
  label,
  options,
  value,
  testIdPrefix,
  onChange,
}: {
  label: string;
  options: Option<T>[];
  value: T;
  testIdPrefix: string;
  onChange: (value: string) => void;
}) {
  return (
    <>
      <DropdownMenuLabel>{label}</DropdownMenuLabel>
      <DropdownMenuRadioGroup value={value} onValueChange={onChange}>
        {options.map(({ value: option, label: optionLabel, hint, icon: Icon }) => (
          <DropdownMenuRadioItem
            key={option}
            value={option}
            // Stay open, so the change can be seen and others made.
            onSelect={(event) => event.preventDefault()}
            data-testid={`${testIdPrefix}-${option}`}
          >
            <Icon className="text-muted-foreground" />
            {optionLabel}
            {hint && <span className="ml-auto text-xs text-muted-foreground">{hint}</span>}
          </DropdownMenuRadioItem>
        ))}
      </DropdownMenuRadioGroup>
    </>
  );
}
