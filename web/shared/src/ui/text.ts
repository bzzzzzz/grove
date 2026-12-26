// How the words of a page look (ux.md, Type and shape; Parts): its title, its headings and labels, a link.

/** The title of a page, and the line under it. */
export const pageTitleClass = "text-[22px] font-semibold tracking-[-0.015em]";
export const pageSubtitleClass = "text-[13px] text-ink-soft max-sm:text-sm";

/** The title of a record or a document, which the headings of its text step down from. */
export const recordTitleClass = "text-2xl font-semibold";

/** The label of a group: Graph, Fields, Linked from. */
export const groupLabelClass = "text-xs font-semibold tracking-wide text-ink-soft uppercase";

/** The heading of a section of a page, darker than a group's label, and the section under a line of its own. */
export const sectionHeadingClass = "text-sm font-semibold text-ink";
export const sectionClass = "flex flex-col gap-2 border-t border-line pt-3";

/** A link in a text or a row of its own. */
export const linkClass = "text-accent-ink underline underline-offset-2";
