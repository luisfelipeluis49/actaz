import {
    type InputHTMLAttributes,
    type KeyboardEvent,
    type ReactNode,
    type RefObject,
    useEffect,
    useId,
    useLayoutEffect,
    useRef,
    useState,
} from 'react';

import { Swap } from '../motion/Swap';
import { canAnimate, px, TEMPO } from '../motion/tempo';
import { Spinner } from './Button';
import { cn } from './cn';
import { CloseIcon } from './icons';
import { controlBase, Input, useFieldAria } from './Input';
import {
    MIN_LETTERS,
    queryOf,
    type RecordKind,
    type RecordOption,
    useRecordSearch,
    useSearchMissing,
} from './record-search';
import { LockIcon, RecordResults } from './RecordResults';

export type RecordPickerProps = {
    kind: RecordKind;
    /** The form field that receives the id. */
    name: string;
    /** The chosen id, as text; empty for none. */
    value: string;
    onChange: (id: string, record: RecordOption | null) => void;
    placeholder?: string;
    /** The chosen record when the page knows it, so its name is in the field from the start. */
    initial?: RecordOption | null;
    /** Names the picker and draws it as one part of a `FilterGroup`, instead of a field of a form. */
    label?: string;
    required?: boolean;
};

const WORDS = {
    case: {
        one: 'processo',
        many: 'Processos',
        none: 'Nenhum processo encontrado.',
        numbered: 'Processo nº',
        placeholder: 'Buscar por número, título ou cliente',
    },
    contact: {
        one: 'contato',
        many: 'Contatos',
        none: 'Nenhum contato encontrado.',
        numbered: 'Contato nº',
        placeholder: 'Buscar por nome, e-mail ou telefone',
    },
    city: {
        one: 'cidade',
        many: 'Cidades',
        none: 'Nenhuma cidade encontrada.',
        numbered: 'Código IBGE',
        placeholder: 'Buscar por nome, como Bom Jesus/PI',
    },
} satisfies Record<RecordKind, Record<string, string>>;

/** The record behind the id: chosen here, known by the page, or only a number. */
function recordOf({ kind, value, initial }: RecordPickerProps, picked: RecordOption | null): RecordOption | null {
    if (value === '') return null;
    const known = [picked, initial].find((record) => record && String(record.id) === value);
    return known ?? { id: Number(value), label: `${WORDS[kind].numbered} ${value}` };
}

type Found = ReturnType<typeof useRecordSearch>;

function messageOf(kind: RecordKind, { state, options, pending }: Found, typed: string): string | null {
    if (state === 'denied') return 'Sem acesso a esta busca.';
    if (state === 'failed') return 'A busca falhou. Tente de novo.';
    if (options.length > 0) return null;
    if (state === 'waiting' || pending) return 'Buscando…';
    if (queryOf(typed) === '') return `Digite ao menos ${MIN_LETTERS} letras para buscar.`;
    return WORDS[kind].none;
}

/** `asked`: the first letters asked for the list, which opens once, with its answer and at its size. */
type Stage = 'closed' | 'asked' | 'open';

/** What is typed, what was found and which result the keyboard is on. */
function usePicker(props: RecordPickerProps) {
    const { kind, value, onChange } = props;
    const [stage, setStage] = useState<Stage>('closed');
    /** Text being typed; `null` while the field only shows the chosen record. */
    const [draft, setDraft] = useState<string | null>(null);
    const [picked, setPicked] = useState<RecordOption | null>(null);
    const [pointed, setPointed] = useState<number | null>(null);
    const typed = draft ?? '';
    const engaged = stage !== 'closed';
    const found = useRecordSearch(kind, typed, engaged);
    useEffect(() => {
        if (stage === 'asked' && !found.pending) setStage('open');
    }, [stage, found.pending]);
    /* Enter takes the first result of a search, never one that answers an older text. */
    const first = !found.pending && !found.recent ? 0 : -1;
    const active = Math.min(pointed ?? first, found.options.length - 1);
    const close = () => {
        setStage('closed');
        setDraft(null);
        setPointed(null);
    };
    const pick = (record: RecordOption | null) => {
        setPicked(record);
        close();
        onChange(record ? String(record.id) : '', record);
    };
    const type = (text: string) => {
        setDraft(text);
        setPointed(null);
        setStage((now) => (now === 'open' ? now : 'asked'));
        if (text === '' && value !== '') onChange('', null);
    };
    const list = { open: stage === 'open', engaged, active, message: messageOf(kind, found, typed) };
    const act = { show: () => setStage('open'), close, pick, type, point: setPointed };
    return { ...found, ...list, ...act, draft, typed, chosen: recordOf(props, picked) };
}

type Picker = ReturnType<typeof usePicker>;

/** Escape closes only the list, so the dialog around the field stays. */
function onPickerKey(event: KeyboardEvent<HTMLInputElement>, picker: Picker) {
    const { open, engaged, options, active } = picker;
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step) {
        event.preventDefault();
        if (!open) return picker.show();
        if (options.length > 0)
            picker.point((Math.max(active, step > 0 ? -1 : 0) + step + options.length) % options.length);
        return undefined;
    }
    if (!engaged || (event.key !== 'Escape' && event.key !== 'Enter')) return undefined;
    event.preventDefault();
    if (event.key === 'Escape') {
        event.stopPropagation();
        return picker.close();
    }
    if (open && active >= 0 && !picker.pending) picker.pick(options[active]);
    return undefined;
}

/** The text field as an ARIA combobox (APG, list autocomplete). The focus stays in it all along. */
function comboboxProps(picker: Picker, listId: string): InputHTMLAttributes<HTMLInputElement> {
    const listed = picker.open && picker.options.length > 0 && !picker.message;
    const active = listed ? picker.options[picker.active] : undefined;
    return {
        role: 'combobox',
        type: 'text',
        autoComplete: 'off',
        spellCheck: false,
        'aria-autocomplete': 'list',
        'aria-expanded': listed,
        'aria-controls': listed ? listId : undefined,
        'aria-activedescendant': active && `${listId}-${active.id}`,
        value: picker.draft ?? picker.chosen?.label ?? '',
        onChange: (event) => picker.type(event.target.value),
        /* A dialog that focuses its first field must not open a list: only a click or Tab does. */
        onClick: (event) => {
            if (picker.chosen && !picker.engaged) event.currentTarget.select();
            picker.show();
        },
        onKeyUp: (event) => event.key === 'Tab' && !picker.chosen && picker.show(),
        onKeyDown: (event) => onPickerKey(event, picker),
        onBlur: () => picker.engaged && picker.close(),
    };
}

/** Results, their announcement and the hidden field with the id: the same for both looks. */
function Outcome({
    kind,
    name,
    value,
    picker,
    listId,
    anchor,
}: Pick<RecordPickerProps, 'kind' | 'name' | 'value'> & {
    picker: Picker;
    listId: string;
    anchor: RefObject<HTMLElement | null>;
}) {
    const { open, options, message, pending } = picker;
    const count = options.length === 1 ? '1 resultado' : `${options.length} resultados`;
    return (
        <>
            <input type="hidden" name={name} value={value} />
            <span role="status" className="sr-only">
                {open && !pending && (message ?? count)}
            </span>
            {open && (
                <RecordResults
                    anchor={anchor}
                    listId={listId}
                    label={WORDS[kind].many}
                    options={options}
                    recent={picker.recent}
                    typed={picker.typed}
                    active={picker.active}
                    message={message}
                    onPick={picker.pick}
                    onPoint={picker.point}
                />
            )}
        </>
    );
}

function LineIcon({ d, className }: { d: string; className: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={cn('pointer-events-none text-foreground-muted', className)}
            fill="none"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d={d} />
        </svg>
    );
}

const MAGNIFIER = 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14Zm9 2-3.5-3.5';
const CHEVRON = 'm6 9 6 6 6-6';

/** At the end of the field: what it does while empty, that it is working, or how to empty it. */
function EndSlot({
    kind,
    picker,
    idle,
    input,
}: {
    kind: RecordKind;
    picker: Picker;
    idle: ReactNode;
    input: RefObject<HTMLInputElement | null>;
}) {
    const state = picker.engaged && picker.pending ? 'busy' : picker.chosen ? 'chosen' : 'idle';
    const clear = () => {
        picker.pick(null);
        input.current?.focus();
    };
    return (
        <Swap value={state} className="shrink-0">
            {state === 'busy' && <Spinner className="text-foreground-muted" />}
            {state === 'idle' && idle}
            {state === 'chosen' && (
                <button
                    type="button"
                    aria-label={`Limpar ${WORDS[kind].one}`}
                    onClick={clear}
                    className="ax-focus-ring relative -m-1.5 grid size-7 cursor-pointer place-items-center rounded-pill text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground"
                >
                    <CloseIcon />
                </button>
            )}
        </Swap>
    );
}

type LookProps = RecordPickerProps & { picker: Picker; listId: string };

/** A field of a form, wired to the `FormField` around it. */
function FieldLook({ picker, listId, ...props }: LookProps) {
    const box = useRef<HTMLDivElement>(null);
    const input = useRef<HTMLInputElement>(null);
    const aria = useFieldAria({ required: props.required });
    const sealed = picker.chosen?.is_sealed && picker.draft === null;
    return (
        <div ref={box} className="relative">
            {sealed && <LockIcon className="absolute top-1/2 left-3 -translate-y-1/2" />}
            <input
                {...aria}
                {...comboboxProps(picker, listId)}
                ref={input}
                placeholder={props.placeholder ?? WORDS[props.kind].placeholder}
                className={cn(controlBase, 'h-10 pr-10 text-ellipsis', sealed && 'pl-8.5')}
            />
            <span className="absolute inset-y-0 right-3 flex items-center">
                <EndSlot
                    kind={props.kind}
                    picker={picker}
                    idle={<LineIcon d={MAGNIFIER} className="size-4" />}
                    input={input}
                />
            </span>
            <Outcome {...props} picker={picker} listId={listId} anchor={box} />
        </div>
    );
}

/** The part takes its new width as its state changes, so what follows slides along. */
function useSmoothWidth(ref: RefObject<HTMLElement | null>, state: string) {
    const last = useRef(0);
    useLayoutEffect(() => {
        const part = ref.current;
        if (!part) return;
        const [before, now] = [last.current, part.offsetWidth];
        last.current = now;
        const steps = [before, now].map((width) => ({ width: px(width), overflow: 'clip' }));
        if (before > 0 && before !== now && canAnimate()) part.animate(steps, TEMPO.move);
    }, [ref, state]);
}

const PART =
    'relative -ml-px flex h-10 max-w-full min-w-0 cursor-pointer items-center gap-2 rounded-[1.25rem] pr-3 pl-4 text-sm whitespace-nowrap transition-colors hover:bg-foreground/5';
const HAIRLINE = 'before:absolute before:left-0 before:h-4 before:w-px before:bg-border-strong/60 before:content-[""]';
const RING =
    'has-[input:focus-visible]:outline-2 has-[input:focus-visible]:-outline-offset-2 has-[input:focus-visible]:outline-ring';
const BARE =
    'min-w-0 border-0 bg-transparent p-0 text-sm text-foreground outline-none placeholder:text-foreground-muted';

const FILTER_FIELD = {
    /* The whole part is the field, as in the other filters. */
    resting: 'absolute inset-0 size-full cursor-pointer opacity-0',
    typing: 'h-10 w-36',
    chosen: 'h-10 field-sizing-content max-w-32 cursor-pointer font-semibold text-ellipsis 2xl:max-w-56',
};

/** One part of a `FilterGroup`: its name turns into a field in place, and the field into the record's name. */
function FilterLook({ picker, listId, label, ...props }: LookProps) {
    const box = useRef<HTMLDivElement>(null);
    const input = useRef<HTMLInputElement>(null);
    const { engaged, chosen } = picker;
    const state = engaged ? 'typing' : chosen ? 'chosen' : 'resting';
    useSmoothWidth(box, `${state} ${chosen?.id}`);
    return (
        <div ref={box} className={cn(PART, HAIRLINE, RING)}>
            {state === 'resting' && <span>{label}</span>}
            <input
                {...comboboxProps(picker, listId)}
                ref={input}
                aria-label={label}
                title={state === 'chosen' ? chosen?.label : undefined}
                placeholder={engaged ? (props.placeholder ?? label) : undefined}
                className={cn(BARE, FILTER_FIELD[state])}
            />
            <EndSlot
                kind={props.kind}
                picker={picker}
                idle={<LineIcon d={CHEVRON} className="size-3.5" />}
                input={input}
            />
            <Outcome {...props} picker={picker} listId={listId} anchor={box} />
        </div>
    );
}

/** The server has no search for this kind yet: the id is typed, as before. */
function NumberLook({ name, value, onChange, label, required }: RecordPickerProps) {
    const shared = {
        name,
        value,
        type: 'number',
        min: 1,
        required,
        onChange: (event: { target: { value: string } }) => onChange(event.target.value, null),
    };
    if (!label) return <Input {...shared} />;
    return (
        <label className={cn(PART, HAIRLINE, RING)}>
            {`${label} (ID)`}
            <input {...shared} className={cn(BARE, 'h-10 w-16 tabular-nums')} />
        </label>
    );
}

/**
 * A field that finds a case, a contact or a city as the person types and keeps its id. In a `FormField` it
 * looks like the other fields; with a `label` it is one part of a `FilterGroup`.
 */
export function RecordPicker(props: RecordPickerProps) {
    const picker = usePicker(props);
    const listId = `records-${useId()}`;
    if (useSearchMissing(props.kind)) return <NumberLook {...props} />;
    const Look = props.label ? FilterLook : FieldLook;
    return <Look {...props} picker={picker} listId={listId} />;
}
