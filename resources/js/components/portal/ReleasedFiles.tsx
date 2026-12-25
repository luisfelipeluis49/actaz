import { formatTimestampBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';

export interface ReleasedFileView {
    /** Random: the only id of the document outside the firm. */
    id: string;
    name: string;
    format: string;
    released_at: string;
}

const strings = portalStrings.cases;

/** Documents of the firm for the client. A plain link, because the answer is a file and not a page. */
export function ReleasedFiles({ files }: { files: ReleasedFileView[] }) {
    return (
        <ul className="mt-3 divide-y divide-border">
            {files.map((file) => (
                <li
                    key={file.id}
                    className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-2.5 text-sm"
                >
                    <div className="min-w-0">
                        <p className="font-medium break-words text-foreground">{file.name}</p>
                        <p className="text-xs text-foreground-muted tabular-nums">
                            {strings.documentReleasedAt(formatTimestampBR(file.released_at), file.format)}
                        </p>
                    </div>
                    <a
                        href={`/portal/arquivos/${file.id}/download`}
                        aria-label={strings.documentDownloadLabel(file.name)}
                        className="ax-focus-ring rounded-control py-1 font-medium text-foreground underline underline-offset-2 hover:no-underline"
                    >
                        {strings.documentDownload}
                    </a>
                </li>
            ))}
        </ul>
    );
}
