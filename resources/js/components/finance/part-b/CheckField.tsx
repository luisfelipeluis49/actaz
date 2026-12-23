import { WIDE } from '../../deadlines/FormDialog';

type CheckFieldProps = {
    label: string;
    /** Shown while it is not ticked: what the check is for. */
    hint: string;
    checked: boolean;
    error?: string;
    onChange: (checked: boolean) => void;
};

/** A statement the person makes, such as "I looked at the portal". Never ticked in advance. */
export function CheckField({ label, hint, checked, error, onChange }: CheckFieldProps) {
    return (
        <div className={WIDE}>
            <label className="flex items-start gap-3 text-sm text-foreground">
                <input
                    className="ax-focus-ring mt-0.5 size-5 shrink-0 accent-primary"
                    type="checkbox"
                    checked={checked}
                    aria-invalid={Boolean(error)}
                    onChange={(e) => onChange(e.target.checked)}
                />
                {label}
            </label>
            {error && (
                <p role="alert" className="mt-1 text-sm font-medium text-danger">
                    {error}
                </p>
            )}
            {!checked && <p className="mt-1 text-xs text-foreground-muted">{hint}</p>}
        </div>
    );
}
