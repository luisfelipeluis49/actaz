import { useId } from 'react';
import { consentText, crm, type ConsentPurpose } from '../../i18n/crm';

interface OptInProps {
    purpose: ConsentPurpose;
    checked: boolean;
    onChange: (checked: boolean) => void;
}

export function IntakeOptIn({ purpose, checked, onChange }: OptInProps) {
    return (
        <label className="flex items-start gap-3">
            <input
                type="checkbox"
                name={purpose}
                checked={checked}
                onChange={(event) => onChange(event.target.checked)}
                className="mt-0.5 size-5 shrink-0 accent-primary"
            />
            <span>{consentText[purpose]}</span>
        </label>
    );
}

export function SensitiveDataNotice({ id, staff = false }: { id: string; staff?: boolean }) {
    return (
        <p
            id={id}
            className="rounded border-l-4 border-warning bg-warning-subtle px-3 py-2 text-sm font-semibold text-warning-emphasis"
        >
            {staff ? crm.staffSensitiveNotice : crm.sensitiveNotice}
        </p>
    );
}

export function PrivacyAcknowledgment({
    checked,
    onChange,
    error,
}: {
    checked: boolean;
    onChange: (checked: boolean) => void;
    error?: string;
}) {
    const errorId = useId();
    return (
        <div className="space-y-2">
            <a href="/privacidade" target="_blank" rel="noopener noreferrer" className="underline underline-offset-2">
                {crm.privacyNotice}
                <span className="sr-only"> {crm.opensInNewTab}</span>
            </a>
            <label className="flex items-start gap-3">
                <input
                    type="checkbox"
                    name="privacy_acknowledged"
                    required
                    checked={checked}
                    onChange={(event) => onChange(event.target.checked)}
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? errorId : undefined}
                    className="mt-0.5 size-5 shrink-0 accent-primary"
                />
                <span>{crm.privacyAcknowledgment}</span>
            </label>
            {error && (
                <p id={errorId} role="alert" className="text-sm text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}
