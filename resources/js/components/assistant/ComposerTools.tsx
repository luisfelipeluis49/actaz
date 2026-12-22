import { type ChangeEvent, useRef } from 'react';

import { assistantText as text, assistenteText } from '../../i18n/assistente';
import { Swap } from '../motion';
import { Spinner } from '../ui';
import { cn } from '../ui/cn';
import { ACCEPT, addFiles, MAX_FILES } from './attachments';
import { IconButton } from './IconButton';
import { Icon } from './icons';
import { Room } from './rooms';
import type { ComposerDraft } from './state';
import { useRecorder } from './useRecorder';

type ToolProps = { draft: ComposerDraft; onChange: (change: Partial<ComposerDraft>) => void };

/** Paperclip and microphone. A recording is one more file. */
export function AttachTools({ draft, onChange }: ToolProps) {
    const input = useRef<HTMLInputElement>(null);
    const add = (added: File[]) => onChange(addFiles(draft.files, added));
    const recorder = useRecorder(
        (file) => add([file]),
        (error) => onChange({ error }),
    );
    const full = draft.files.length >= MAX_FILES;
    const choose = (event: ChangeEvent<HTMLInputElement>) => {
        const chosen = Array.from(event.target.files ?? []);
        event.target.value = '';
        if (chosen.length > 0) add(chosen);
    };
    return (
        <>
            <input ref={input} type="file" multiple hidden accept={ACCEPT} onChange={choose} data-assistant="files" />
            <IconButton icon="clip" label={text.composer.attach} off={full} onClick={() => input.current?.click()} />
            <IconButton
                icon="mic"
                label={recorder.recording ? text.composer.stopRecording : text.composer.record}
                off={full && !recorder.recording}
                aria-pressed={recorder.recording}
                onClick={recorder.toggle}
                className={cn(recorder.recording && 'bg-danger-subtle text-danger-emphasis')}
            />
            {recorder.recording && (
                <Room axis="inline">
                    <span role="status" className="pr-2 text-xs whitespace-nowrap text-danger">
                        {text.composer.recording}
                    </span>
                </Room>
            )}
        </>
    );
}

/** How the assistant reasons. Automatic unless someone has a reason. */
export function ModeSelect({ draft, onChange }: ToolProps) {
    return (
        <span className="relative inline-flex items-center text-foreground-muted">
            <select
                value={draft.mode}
                aria-label={text.composer.mode}
                title={text.composer.mode}
                onChange={(event) => onChange({ mode: event.target.value })}
                className="ax-focus-ring h-8 appearance-none rounded-full bg-transparent pr-7 pl-3 text-[0.8125rem] transition-colors duration-150 [field-sizing:content] hover:bg-foreground/8 hover:text-foreground"
            >
                {assistenteText.routingModeOptions.map(({ value, label }) => (
                    <option key={value} value={value}>
                        {label}
                    </option>
                ))}
            </select>
            <Icon name="chevron" className="pointer-events-none absolute right-2.5 size-3.5" />
        </span>
    );
}

export function SendButton({ ready, sending, small }: { ready: boolean; sending: boolean; small?: boolean }) {
    return (
        <button
            type="submit"
            aria-label={sending ? text.composer.sending : text.composer.send}
            aria-disabled={!ready || sending || undefined}
            aria-busy={sending || undefined}
            className={cn(
                'ax-send ax-focus-ring grid shrink-0 cursor-pointer place-items-center rounded-full',
                small ? 'size-8' : 'size-9',
            )}
        >
            <Swap value={sending}>{sending ? <Spinner /> : <Icon name="send" className="size-4.5" />}</Swap>
        </button>
    );
}
