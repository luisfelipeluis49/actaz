import { useForm } from '@inertiajs/react';
import { type FormEvent, type RefObject, useId, useRef } from 'react';

import { inicioText } from '../../i18n/inicio';
import { NotConfigured } from '../assistant/AiOffNotice';
import { useAssistantState, useLink } from '../assistant/context';
import { Swap } from '../motion';
import { Card, Spinner } from '../ui';

const text = inicioText.assistant;

function SendArrow() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="M5 12h14M13 6l6 6-6 6" />
        </svg>
    );
}

function Suggestions({ onChoose }: { onChoose: (suggestion: string) => void }) {
    return (
        <div className="mt-3 flex flex-wrap gap-2">
            {text.suggestions.map((suggestion) => (
                <button
                    key={suggestion}
                    type="button"
                    onClick={() => onChoose(suggestion)}
                    className="ax-lit-chip ax-focus-ring h-8 cursor-pointer rounded-pill px-3 text-xs font-medium"
                >
                    {suggestion}
                </button>
            ))}
        </div>
    );
}

type FieldProps = {
    value: string;
    onChange: (value: string) => void;
    field: RefObject<HTMLInputElement | null>;
    sending: boolean;
    /** Id of the message under the field, when the last request was refused. */
    errorId?: string;
};

function PromptField({ value, onChange, field, sending, errorId }: FieldProps) {
    return (
        <div className="ax-lit-field flex h-12 items-center gap-2 rounded-pill pr-1.5 pl-4">
            <input
                ref={field}
                name="prompt"
                value={value}
                onChange={(event) => onChange(event.target.value)}
                placeholder={text.placeholder}
                aria-label={text.field}
                aria-invalid={errorId ? true : undefined}
                aria-describedby={errorId}
                required
                minLength={3}
                maxLength={4000}
                autoComplete="off"
                className="h-full min-w-0 flex-1 bg-transparent text-sm outline-none"
            />
            <button
                type="submit"
                aria-label={text.send}
                aria-disabled={sending}
                className="ax-focus-ring grid size-9 shrink-0 cursor-pointer place-items-center rounded-full bg-highlight text-highlight-foreground transition-transform hover:scale-105 active:scale-95"
            >
                <Swap value={sending}>{sending ? <Spinner /> : <SendArrow />}</Swap>
            </button>
        </div>
    );
}

/** A request to the assistant, from where the day starts. It answers on its own page. */
export function AskCard() {
    const { available } = useLink();
    const off = useAssistantState((state) => state.aiEnabled === false);
    if (available && off) {
        return (
            <Card className="p-5">
                <NotConfigured as="h2" />
            </Card>
        );
    }
    return <AskForm />;
}

function AskForm() {
    const { data, setData, post, processing, errors } = useForm({ prompt: '', routing_mode: 'automatico' });
    const field = useRef<HTMLInputElement>(null);
    const id = useId();
    const write = (prompt: string) => setData('prompt', prompt);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!processing) post('/erp/juridico/agentes');
    };
    const choose = (suggestion: string) => {
        write(suggestion);
        field.current?.focus();
    };
    const errorId = errors.prompt ? `${id}-error` : undefined;
    return (
        <section aria-labelledby={`${id}-title`} className="ax-lit rounded-card p-5 shadow-elev-1">
            <h2 id={`${id}-title`} className="text-[1.0625rem] leading-snug font-semibold">
                {text.title}
            </h2>
            <p className="mt-1.5 max-w-md text-[0.8125rem] leading-relaxed opacity-90">{text.intro}</p>
            <form onSubmit={submit} className="mt-4">
                <PromptField
                    value={data.prompt}
                    onChange={write}
                    field={field}
                    sending={processing}
                    errorId={errorId}
                />
                {errorId && (
                    <p id={errorId} role="alert" className="mt-2 text-[0.8125rem] font-medium">
                        {errors.prompt}
                    </p>
                )}
                <Suggestions onChoose={choose} />
            </form>
        </section>
    );
}
