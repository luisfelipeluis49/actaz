/** What may travel with a request: the limits of the server, told before the files are sent. */
import { assistantText as text } from '../../i18n/assistente';

export const ACCEPT =
    '.pdf,image/jpeg,image/png,image/webp,image/heic,image/heif,audio/mpeg,audio/mp3,audio/wav,audio/m4a,audio/ogg,audio/webm,video/mp4,video/webm';

export const MAX_FILES = 5;
const MB = 1024 * 1024;
const MAX_FILE = 10 * MB;
const MAX_ALL = 15 * MB;

export function sizeWords(bytes: number): string {
    if (bytes < MB) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / MB).toFixed(1).replace('.', ',')} MB`;
}

type Added = { files: File[]; error: string | null };

/** The files that fit, and the words for the ones that do not. */
export function addFiles(files: File[], added: File[]): Added {
    const tooBig = added.find((file) => file.size > MAX_FILE);
    const all = [...files, ...added.filter((file) => file.size <= MAX_FILE)];
    if (all.reduce((sum, file) => sum + file.size, 0) > MAX_ALL) {
        return { files, error: text.composer.filesTooBig };
    }
    if (tooBig) return { files: all.slice(0, MAX_FILES), error: text.composer.fileTooBig(tooBig.name) };
    return { files: all.slice(0, MAX_FILES), error: all.length > MAX_FILES ? text.composer.tooManyFiles : null };
}
