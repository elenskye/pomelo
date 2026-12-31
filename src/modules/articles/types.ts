// What the page (ArticlesPage.tsx, Shelf.tsx) and the writing box (NativeEditor.tsx) hand each other.
import type { ReactNode } from "react";
import type { LeaveSaver } from "@/app/leaveProtocol";
import type { Pick } from "@/shared/links/links";
import type { Article } from "./api";

export type BarMode = "always" | "select";
/** The text's look (设置): font size (px), line height (× the size), the space after each line (em; a blank line is a whole line, as in Bear), the column's width (null: all of it), the bar. */
export type Look2 = { size: number; leading: number; para: number; width: number | null; bar: BarMode };
/** Bear's spacing (its default, measured): 17 px, lines 1.9 apart, a fifth of the size after each line, blank lines whole. */
export const DEFAULT_LOOK: Look2 = { size: 17, leading: 1.9, para: 0.2, width: 680, bar: "always" };

export type EditorHandle = LeaveSaver & {
  /** Saves what is written; false: it couldn't be saved (said in a toast) — whoever is about to take the editor away asks first. */
  flush: () => Promise<boolean>;
  /** The keyboard is the text's, the caret where it was. */
  focus: () => void;
  /** 书架: the editor draws the dragged card itself (Carry.swift). `told`: it has it now; false: Esc put it back. */
  carry: {
    start: (box: { x: number; y: number; w: number; h: number }, grab: { x: number; y: number }, told: (on: boolean) => void) => void;
    /** Let go: `line` goes into the text there (none: nothing does), with the `note` in it. */
    end: (at: { x: number; y: number } | null, line: string | null, note?: Pick) => Promise<boolean>;
  };
};

export type EditorProps = {
  /** null: a new one, created by its first save. */
  article: Article | null;
  /** A new one's first text (an empty heading; in a tag view the tag on the second line); the caret ends line 1. */
  seed?: string;
  tags: string[];
  look: Look2;
  onBar: (mode: BarMode) => void;
  /** The article now has an id (a new one got saved). */
  onCreated: (a: Article) => void;
  /** A save landed: the article as it is now. */
  onSaved: (a: Article) => void;
  onOpenTag: (tag: string) => void;
  readOnly?: boolean;
  /** Header row over the text (the article's ⋯, 专心写). */
  head?: ReactNode;
};
