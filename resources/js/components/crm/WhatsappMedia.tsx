import { whatsappText } from '../../i18n/whatsapp';
import { Badge } from '../ui';
import type { MessageItem } from './whatsapp-types';

type MediaKind = keyof typeof whatsappText.media.kinds;

/** Friendly kind for a MIME type; never shows the raw type to the user. */
export function mediaKind(mime: string | null): MediaKind {
    const type = (mime ?? '').toLowerCase();
    if (type === 'application/pdf') return 'pdf';
    if (type.startsWith('image/')) return 'image';
    if (type.startsWith('audio/')) return 'audio';
    if (type.startsWith('video/')) return 'video';
    return 'document';
}

function AttachmentIcon() {
    return (
        <svg aria-hidden="true" viewBox="0 0 24 24" className="size-4 shrink-0" fill="none" stroke="currentColor">
            <path
                d="m21 11-8.5 8.5a5 5 0 0 1-7-7L14 4a3.5 3.5 0 0 1 5 5l-8.5 8.5a2 2 0 0 1-3-3L15 7"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

function AttachmentChip({ url, mime }: { url: string; mime: string | null }) {
    const kind = whatsappText.media.kinds[mediaKind(mime)];
    return (
        <div
            data-media="stored"
            className="mt-2 flex flex-wrap first:mt-0 items-center gap-2 rounded-control border border-border bg-surface px-3 py-2 text-foreground"
        >
            <AttachmentIcon />
            <span className="text-xs font-semibold">{kind}</span>
            <a
                href={url}
                download
                target="_blank"
                rel="noopener noreferrer"
                className="ax-focus-ring ml-auto inline-flex min-h-6 items-center rounded-control text-xs font-medium text-primary underline underline-offset-2"
            >
                {whatsappText.media.download}
                <span className="sr-only"> ({kind})</span>
            </a>
        </div>
    );
}

/** Attachment of a message: a download chip when stored in the Vault, a neutral badge otherwise. */
export function MessageMedia({ msg }: { msg: MessageItem }) {
    if (msg.media_status === 'stored' && msg.media_download_url && msg.media_download_url.startsWith('/erp/')) {
        return <AttachmentChip url={msg.media_download_url} mime={msg.media_mime_type} />;
    }
    if (msg.media_status === 'rejected' || msg.media_status === 'failed') {
        return (
            <div className="mt-2 first:mt-0" data-media={msg.media_status}>
                <Badge tone="neutral">
                    {msg.media_status === 'rejected' ? whatsappText.media.rejected : whatsappText.media.failed}
                </Badge>
            </div>
        );
    }
    return null;
}
