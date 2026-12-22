import { type FormEvent, type ReactNode, type RefObject, useId, useRef, useState } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { cn } from '../ui/cn';
import { FileChips, GrowingText } from './ComposerField';
import { AttachTools, ModeSelect, SendButton } from './ComposerTools';
import type { Outcome } from './desk';
import { ErrorLine } from './ErrorLine';
import type { ComposerDraft } from './state';

/** The server's rule: anything shorter is not a request. */
export const PROMPT_MIN = 3;

/** `line` is one row inside a card; `page` is the large one of the Assistente page. */
export type ComposerSize = 'line' | 'panel' | 'page';

export type ComposerProps = {
    size?: ComposerSize;
    draft: ComposerDraft;
    onChange: (change: Partial<ComposerDraft>) => void;
    /** Sends what is written. The new card grows out of `origin`, the field itself. */
    onSend: (prompt: string, origin: HTMLElement) => Promise<Outcome>;
    placeholder?: string;
    label?: string;
    /** Files of a sealed case never go to the AI provider. */
    sealed?: boolean;
    /** Shown inside the field, over the text. */
    context?: ReactNode;
    field?: RefObject<HTMLTextAreaElement | null>;
    /** Marks the composer that answers a call for the cursor. */
    main?: boolean;
};

const TEXT: Record<ComposerSize, string> = {
    line: 'max-h-[calc(8lh+1rem)] py-2 pl-4 text-sm leading-5',
    panel: 'max-h-[calc(8lh+0.875rem)] px-4 pt-3 pb-0.5 text-sm leading-5',
    page: 'max-h-[calc(8lh+1.25rem)] min-h-[calc(2lh+1.25rem)] px-5 pt-4 pb-1 text-base leading-6',
};

/** Sends once at a time. The field keeps its focus, and its text until the server has taken it. */
function useSending({ draft, onChange, onSend }: ComposerProps, field: RefObject<HTMLTextAreaElement | null>) {
    const box = useRef<HTMLDivElement>(null);
    const [sending, setSending] = useState(false);
    const prompt = draft.text.trim();
    const send = async () => {
        field.current?.focus();
        if (sending || prompt === '' || !box.current) return;
        if (prompt.length < PROMPT_MIN) return onChange({ error: text.composer.tooShort });
        setSending(true);
        onChange({ error: null });
        const outcome = await onSend(prompt, box.current);
        setSending(false);
        if (!outcome.ok) onChange({ error: outcome.message || null });
    };
    return { box, sending, ready: prompt.length >= PROMPT_MIN, send };
}

type ToolsProps = Pick<ComposerProps, 'draft' | 'onChange' | 'sealed'> & {
    line: boolean;
    ready: boolean;
    sending: boolean;
};

/** Files and mode on the left, the round button on the right; a one-line composer has only the button. */
function Tools({ draft, onChange, sealed, line, ready, sending }: ToolsProps) {
    return (
        <div className={cn('flex items-center', line ? 'p-0.5' : 'p-1.5')}>
            {!line && !sealed && <AttachTools draft={draft} onChange={onChange} />}
            {!line && <ModeSelect draft={draft} onChange={onChange} />}
            <span className="ml-auto">
                <SendButton ready={ready} sending={sending} small={line} />
            </span>
        </div>
    );
}

/** Where a request is written: its context, its text, its files, and one round button. */
export function Composer(props: ComposerProps) {
    const { size = 'panel', draft, onChange, sealed = false, context, main = false } = props;
    const own = useRef<HTMLTextAreaElement>(null);
    const field = props.field ?? own;
    const errorId = useId();
    const { box, sending, ready, send } = useSending(props, field);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        void send();
    };
    const line = size === 'line';
    return (
        <form onSubmit={submit} data-assistant={main ? 'composer' : 'follow-up'} className="min-w-0">
            <div
                ref={box}
                data-invalid={draft.error ? '' : undefined}
                data-size={size}
                className={cn('ax-composer rounded-[1.25rem]', line && 'flex items-end')}
            >
                {context}
                <GrowingText
                    field={field}
                    grows={size === 'panel' ? 'up' : 'down'}
                    value={draft.text}
                    label={props.label ?? text.composer.label}
                    placeholder={props.placeholder ?? text.composer.placeholder}
                    describedBy={draft.error ? errorId : undefined}
                    invalid={draft.error !== null}
                    readOnly={sending}
                    className={TEXT[size]}
                    onChange={(value) => onChange({ text: value, error: null })}
                    onSubmit={() => void send()}
                />
                {!sealed && !line && <FileChips files={draft.files} onChange={(files) => onChange({ files })} />}
                <Tools {...{ draft, onChange, sealed, line, ready, sending }} />
            </div>
            <ErrorLine id={errorId} words={draft.error} className="px-4 pt-1.5" />
        </form>
    );
}
