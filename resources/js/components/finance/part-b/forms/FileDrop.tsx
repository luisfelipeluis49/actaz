import { type DragEvent, type ReactNode, useEffect, useRef, useState } from 'react';

import { sizeProblem } from '../../../../lib/upload-limit';
import { Swap } from '../../../motion';
import { cn, useFieldAria } from '../../../ui';

export type FileDropProps = {
    name: string;
    /** Types or extensions, as in the browser's own attribute: ".ofx,.csv". A dropped file must be one too. */
    accept: string;
    /** The largest file the server takes, in bytes. */
    maxBytes: number | undefined;
    file: File | null;
    onFile: (file: File | null) => void;
    /** "Arraste o extrato para cá ou escolha o arquivo". */
    invitation: string;
    /** What is accepted: "PDF, JPEG ou PNG, até 10 MB". */
    hint: string;
    /** `area` fills a dialog; `row` is one line, for a place among other things. */
    shape?: 'area' | 'row';
    required?: boolean;
    'aria-label'?: string;
    /** At the end of the line once there is a file: the button that sends it. */
    children?: ReactNode;
};

const KILOBYTE = 1024;

export function fileSize(bytes: number): string {
    if (bytes < KILOBYTE * KILOBYTE) return `${Math.max(1, Math.round(bytes / KILOBYTE))} KB`;
    return `${(bytes / KILOBYTE / KILOBYTE).toFixed(1).replace('.', ',')} MB`;
}

/** Why the file will not do. The browser filters what is chosen, not what is dropped. */
function refusalOf(file: File, accept: string, maxBytes: number | undefined): string | null {
    const name = file.name.toLowerCase();
    const kinds = accept.toLowerCase().split(',');
    const accepted = kinds.some((kind) => (kind.startsWith('.') ? name.endsWith(kind) : file.type === kind));
    if (!accepted) return 'Este tipo de arquivo não é aceito.';
    return sizeProblem(file, maxBytes);
}

const ARROW_UP = 'M12 16V5m0 0L7.5 9.5M12 5l4.5 4.5M5 16.5V18a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-1.5';
const PAGE = 'M13.5 3.5H7a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9l-5.5-5.5Zm0 0V9H19';

function Mark({ chosen }: { chosen: boolean }) {
    return (
        <span className="grid size-9 shrink-0 place-items-center rounded-full bg-surface-subtle text-foreground-muted">
            <Swap value={chosen}>
                <svg
                    aria-hidden="true"
                    viewBox="0 0 24 24"
                    className="size-[1.125rem]"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.8"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                >
                    <path d={chosen ? PAGE : ARROW_UP} />
                </svg>
            </Swap>
        </span>
    );
}

/** Whether a file is being held over the field. */
function useHeld() {
    const [held, setHeld] = useState(false);
    const over = { onDragEnter: () => setHeld(true), onDragLeave: () => setHeld(false), onDrop: () => setHeld(false) };
    const onDragOver = (event: DragEvent) => event.dataTransfer.types.includes('Files') && setHeld(true);
    return { held, handlers: { ...over, onDragOver } };
}

/** Takes the file, or says why not. Once it is sent or refused, the same file can be chosen again. */
function useTaking({ accept, maxBytes, file, onFile }: FileDropProps) {
    const field = useRef<HTMLInputElement>(null);
    const [refusal, setRefusal] = useState<string | null>(null);
    useEffect(() => {
        if (!file && field.current) field.current.value = '';
    }, [file]);
    const take = (chosen: File | null) => {
        const problem = chosen && refusalOf(chosen, accept, maxBytes);
        setRefusal(problem);
        onFile(problem ? null : chosen);
    };
    return { field, refusal, take };
}

function Words({ file, refusal, invitation, hint }: FileDropProps & { refusal: string | null }) {
    return (
        <span className="min-w-0 flex-1 basis-auto">
            <span className="block truncate font-medium text-foreground">{file?.name ?? invitation}</span>
            <span
                aria-live="polite"
                className={cn('mt-0.5 block text-xs', refusal ? 'text-danger' : 'text-foreground-muted')}
            >
                {refusal ?? (file ? fileSize(file.size) : hint)}
            </span>
        </span>
    );
}

const LOOK = {
    area: 'min-h-36 flex-col justify-center px-6 py-6 text-center',
    row: 'min-h-14 flex-row px-3 py-2',
};

/**
 * A file field with room to drop into. The browser's own field covers it unseen, so choosing, dropping
 * and the keyboard work as everywhere else.
 */
export function FileDrop(props: FileDropProps) {
    const { name, accept, file, invitation, shape = 'area', children } = props;
    const { field, refusal, take } = useTaking(props);
    const { held, handlers } = useHeld();
    const aria = useFieldAria({ 'aria-label': props['aria-label'], required: props.required });
    return (
        <div
            className={cn(
                'relative flex items-center gap-3 rounded-card border border-dashed border-border-strong text-sm transition-colors',
                'hover:border-foreground-muted has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-ring',
                LOOK[shape],
                held && 'border-primary bg-primary/5',
                file && 'border-solid',
            )}
        >
            <Mark chosen={file !== null} />
            <Words {...props} refusal={refusal} />
            <input
                {...aria}
                {...handlers}
                ref={field}
                type="file"
                name={name}
                accept={accept}
                title={file ? 'Trocar o arquivo' : invitation}
                onChange={(event) => take(event.target.files?.[0] ?? null)}
                className="absolute inset-0 size-full cursor-pointer opacity-0"
            />
            {file && children && <span className="relative shrink-0">{children}</span>}
        </div>
    );
}
