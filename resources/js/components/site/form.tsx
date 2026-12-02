import type { ReactNode } from 'react';

import arrowDown from '../../../images/site/arrow-down.svg';
import { cx, type } from './ui';

const control =
    'w-full border-[0.09375rem] border-field bg-transparent px-[1.875rem] py-5 font-body text-lg text-ink-strong placeholder:text-ink-strong/70 focus:outline-2 focus:outline-offset-2 focus:outline-navy';

type FieldProps = {
    id: string;
    label: ReactNode;
    error?: string;
    children: ReactNode;
};

export function Field({ id, label, error, children }: FieldProps) {
    return (
        <div className="flex flex-1 flex-col gap-5">
            <label htmlFor={id} className={cx(type.h5, 'text-ink-strong')}>
                {label}
            </label>
            {children}
            {error && (
                <p id={`${id}-error`} className="text-base text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}

type InputProps = React.InputHTMLAttributes<HTMLInputElement> & { error?: string };

export function TextInput({ error, className, ...props }: InputProps) {
    return (
        <input
            {...props}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? `${props.id}-error` : undefined}
            className={cx(control, className)}
        />
    );
}

type SelectProps = React.SelectHTMLAttributes<HTMLSelectElement> & { error?: string; placeholder: string };

export function Select({ error, placeholder, children, className, ...props }: SelectProps) {
    return (
        <div className="relative">
            <select
                {...props}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${props.id}-error` : undefined}
                className={cx(control, 'appearance-none pr-16', className)}
            >
                <option value="">{placeholder}</option>
                {children}
            </select>
            <img
                src={arrowDown}
                alt=""
                aria-hidden
                className="pointer-events-none absolute top-1/2 right-[1.875rem] size-6 -translate-y-1/2 px-[0.2656rem] py-[0.4844rem]"
            />
        </div>
    );
}

type TextAreaProps = React.TextareaHTMLAttributes<HTMLTextAreaElement> & { error?: string };

export function TextArea({ error, className, ...props }: TextAreaProps) {
    return (
        <textarea
            {...props}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? `${props.id}-error` : undefined}
            className={cx(control, 'resize-y', className)}
        />
    );
}

/** Hidden honeypot field: bots fill it, people never see it. */
export function Honeypot({ value, onChange }: { value: string; onChange: (v: string) => void }) {
    return (
        <div aria-hidden className="absolute -left-[520.8dvw] h-px w-px overflow-hidden">
            <label htmlFor="website">Website</label>
            <input
                id="website"
                name="website"
                tabIndex={-1}
                autoComplete="off"
                value={value}
                onChange={(e) => onChange(e.target.value)}
            />
        </div>
    );
}

export function ConsentCheckbox({
    checked,
    onChange,
    error,
}: {
    checked: boolean;
    onChange: (v: boolean) => void;
    error?: string;
}) {
    return (
        <div className="flex flex-col gap-2">
            <label className="flex items-start gap-3 text-base">
                <input
                    type="checkbox"
                    name="lgpd_consent"
                    checked={checked}
                    onChange={(e) => onChange(e.target.checked)}
                    className="mt-1 size-5 accent-navy"
                    aria-invalid={error ? true : undefined}
                />
                <span>
                    Autorizo o uso dos meus dados pessoais para que o escritório entre em contato comigo sobre esta
                    solicitação, nos termos da Lei Geral de Proteção de Dados (Lei 13.709/2018).
                </span>
            </label>
            {error && <p className="text-base text-red-700">{error}</p>}
        </div>
    );
}

export function SubmitButton({ children, disabled }: { children: ReactNode; disabled?: boolean }) {
    return (
        <button
            type="submit"
            disabled={disabled}
            className="w-[15.62dvw] max-w-full bg-navy p-2.5 font-display text-xl text-white hover:opacity-90 disabled:opacity-60 xl:text-2xl"
        >
            {children}
        </button>
    );
}
