import { FormField, useFieldAria } from '@/components/ui';

interface InputProps {
    accept: string;
    onFile: (file: File | null) => void;
    /** Tells whether the chosen file may be sent. */
    take?: (input: HTMLInputElement) => File | null;
}

function FileInput({ accept, onFile, take }: InputProps) {
    const aria = useFieldAria({});
    return (
        <input
            {...aria}
            type="file"
            accept={accept}
            onChange={(e) => onFile(take ? take(e.target) : (e.target.files?.[0] ?? null))}
            className="ax-focus-ring block w-full min-w-0 rounded-control border border-dashed border-border-strong bg-input p-2 text-sm text-foreground-muted file:mr-3 file:h-8 file:cursor-pointer file:rounded-pill file:border-0 file:bg-foreground/8 file:px-3.5 file:text-[0.8125rem] file:font-medium file:text-foreground"
        />
    );
}

/** A file to send. The browser itself says which one was chosen. */
export default function FileField({
    label,
    hint,
    error,
    ...input
}: InputProps & { label: string; hint?: string; error?: string }) {
    return (
        <FormField label={label} hint={hint} error={error}>
            <FileInput {...input} />
        </FormField>
    );
}
