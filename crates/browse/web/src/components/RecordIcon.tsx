import { File, FileText, Folder, Image } from "lucide-react";

/** The icon of a record by what it holds: a folder when it has no content of its own. */
export function RecordIcon({ mediaType, className }: { mediaType: string | null; className: string }) {
  const Icon = !mediaType
    ? Folder
    : mediaType.startsWith("image/")
      ? Image
      : mediaType.startsWith("text/")
        ? FileText
        : File;
  return <Icon aria-hidden="true" className={className} />;
}
