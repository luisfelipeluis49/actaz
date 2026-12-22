import { type KeyboardEvent, type RefObject, useLayoutEffect, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { followHeight, Lively } from '../motion';
import { cn } from '../ui/cn';
import { sizeWords } from './attachments';
import { IconButton } from './IconButton';
import { Icon } from './icons';
import { Room } from './rooms';
import { Words } from './Words';

const PROMPT_MAX = 4000;

type GrowingTextProps = {
    field: RefObject<HTMLTextAreaElement | null>;
    /** Where the room for a new line is: the lines already written stay where they are. */
    grows: 'up' | 'down';
    value: string;
    label: string;
    placeholder: string;
    describedBy?: string;
    invalid: boolean;
    readOnly: boolean;
    className?: string;
    onChange: (value: string) => void;
    onSubmit: () => void;
};

/** Enter sends and Shift+Enter breaks the line. An accent still being typed is not an Enter. */
const isSend = (event: KeyboardEvent) => event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing;

/** A field as tall as its text. */
export function GrowingText(props: GrowingTextProps) {
    const { field, grows, value, label, placeholder, describedBy, invalid, readOnly, className, onChange, onSubmit } =
        props;
    const frame = useRef<HTMLDivElement>(null);
    const content = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        if (!frame.current || !content.current) return undefined;
        return followHeight(frame.current, content.current);
    }, []);
    return (
        <div ref={frame} className={cn('flex min-w-0 flex-1 flex-col', grows === 'up' && 'justify-end')}>
            <div ref={content} className="shrink-0">
                <textarea
                    ref={field}
                    name="prompt"
                    rows={1}
                    value={value}
                    maxLength={PROMPT_MAX}
                    readOnly={readOnly}
                    aria-label={label}
                    aria-invalid={invalid || undefined}
                    aria-describedby={describedBy}
                    placeholder={placeholder}
                    onChange={(event) => onChange(event.target.value)}
                    onKeyDown={(event) => {
                        if (!isSend(event)) return;
                        event.preventDefault();
                        onSubmit();
                    }}
                    className={cn(
                        'ax-growing-field block w-full bg-transparent text-foreground outline-none placeholder:text-foreground-muted',
                        className,
                    )}
                />
            </div>
        </div>
    );
}

/** Something the request takes with it: a file, a case, a workflow. */
export const chipClass =
    'inline-flex h-7 max-w-full items-center gap-1.5 rounded-full bg-foreground/7 pl-2.5 text-xs text-foreground';

/** The files that will go with the request. */
export function FileChips({ files, onChange }: { files: File[]; onChange: (files: File[]) => void }) {
    if (files.length === 0) return null;
    return (
        <Room className="px-3 pt-1">
            <Lively className="relative flex flex-wrap gap-1.5">
                {files.map((file) => (
                    <li
                        key={`${file.name}-${file.size}-${file.lastModified}`}
                        className={cn(chipClass, 'list-none pr-0.5')}
                    >
                        <Icon name="clip" className="size-3.5 text-foreground-muted" />
                        <span className="truncate">{file.name}</span>
                        <span className="shrink-0 text-foreground-muted tabular-nums">{sizeWords(file.size)}</span>
                        <IconButton
                            icon="close"
                            label={text.composer.removeFile(file.name)}
                            onClick={() => onChange(files.filter((other) => other !== file))}
                            className="size-6 [&_svg]:size-3"
                        />
                    </li>
                ))}
            </Lively>
        </Room>
    );
}

type ContextChipProps = {
    kind: 'case' | 'contact';
    label: string;
    sealed: boolean;
    /** Left out where the question cannot be about anything else. */
    onRemove?: () => void;
};

/** What the question is about: the case or contact on the screen behind. */
export function ContextChip({ kind, label, sealed, onRemove }: ContextChipProps) {
    return (
        <Room className="px-2.5 pt-2.5">
            <span
                data-assistant="context"
                title={sealed ? text.composer.sealed : undefined}
                className={cn(chipClass, onRemove ? 'pr-0.5' : 'pr-2.5')}
            >
                <NavIcon
                    name={sealed ? 'lock' : kind === 'case' ? 'briefcase' : 'user'}
                    className="size-3.5 shrink-0 text-foreground-muted"
                />
                <Words about={label} className="ax-words font-medium">
                    {text.composer.context[kind]} {label}
                </Words>
                {sealed && <span className="shrink-0 text-foreground-muted">{text.composer.noAttachments}</span>}
                {onRemove && (
                    <IconButton
                        icon="close"
                        label={text.composer.removeContext}
                        onClick={onRemove}
                        className="size-6 [&_svg]:size-3"
                    />
                )}
            </span>
        </Room>
    );
}
