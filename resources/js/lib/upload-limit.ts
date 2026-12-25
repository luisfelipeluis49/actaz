/** The words about a file that is larger than the server takes. The limits come from the server. */

const KILOBYTE = 1024;
const MEGABYTE = 1024 * KILOBYTE;

/** Rounded up to one decimal, so that a file over the limit never reads the same as the limit. */
export function sizeWords(bytes: number): string {
    if (bytes < MEGABYTE) return `${Math.max(1, Math.ceil(bytes / KILOBYTE))} KB`;
    const tenths = Math.ceil((bytes / MEGABYTE) * 10) / 10;
    return `${String(tenths).replace('.', ',')} MB`;
}

export function tooLargeWords(size: number, max: number): string {
    return `O arquivo tem ${sizeWords(size)}. O máximo é ${sizeWords(max)}.`;
}

/** Why the file cannot be sent, or `null`. Without a limit from the server, the server decides. */
export function sizeProblem(file: File | null | undefined, max: number | undefined): string | null {
    return file && max && file.size > max ? tooLargeWords(file.size, max) : null;
}

/** For a `413`, when the file passed our own limit and something on the way still refused it. */
export function refusedWords(max: number | undefined): string {
    const limit = max ? ` O máximo é ${sizeWords(max)}.` : '';
    return `O arquivo é grande demais para ser enviado.${limit}`;
}
