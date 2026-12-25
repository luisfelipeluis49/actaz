import { useEffect } from 'react';

import { Reveal } from '../motion';
import { Button, FormField, Select } from '../ui';
import { choiceClass } from './surface';
import { type CasePeople, type People, type Person, type Purpose, useCasePeople } from './useCasePeople';

type Choose = (id: string, addToTeam: boolean) => void;

type PickerProps = {
    id?: string;
    label?: string;
    hint?: string;
    placeholder?: string;
    value: string;
    addToTeam?: boolean;
    error?: string;
    onChange: Choose;
};

const optionsOf = (people: Person[]) =>
    people.map(({ id, name }) => (
        <option key={id} value={id}>
            {name}
        </option>
    ));

const has = (people: Person[], value: string) => people.some(({ id }) => String(id) === value);

function AddToTeam({ id, person, checked, onChange }: { id: string; person: Person } & CheckProps) {
    return (
        <Reveal className="mt-3">
            <label className="flex cursor-pointer items-start gap-2.5 text-sm">
                <input
                    id={id}
                    type="checkbox"
                    checked={checked}
                    onChange={(e) => onChange(e.target.checked)}
                    className={`${choiceClass} mt-0.5`}
                />
                <span>
                    Incluir {person.name} na equipe do processo
                    <span className="mt-0.5 block text-[0.8125rem] leading-relaxed text-foreground-muted">
                        Hoje esta pessoa não tem acesso a ele. Na equipe, passa a ver o processo inteiro.
                    </span>
                </span>
            </label>
        </Reveal>
    );
}

type CheckProps = { checked: boolean; onChange: (checked: boolean) => void };

/** The people of one case; those without access stand apart, and choosing one offers to put them on the team. */
export function PeopleSelect({
    people: { eligible, addable },
    current,
    disabled,
    ...props
}: PickerProps & { people: People; current?: { id: number; label: string } | null; disabled?: boolean }) {
    const { id = 'assignee_id', label = 'Responsável', value, addToTeam = false, onChange } = props;
    const outsider = addable.find((person) => String(person.id) === value);
    return (
        <div>
            <FormField id={id} label={label} error={props.error} hint={props.hint}>
                <Select
                    value={value}
                    onChange={(e) => onChange(e.target.value, false)}
                    placeholder={props.placeholder ?? 'Sem responsável'}
                    disabled={disabled}
                    className="truncate"
                >
                    {current && <option value={current.id}>{current.label}</option>}
                    {optionsOf(eligible)}
                    {addable.length > 0 && <optgroup label="Sem acesso a este processo">{optionsOf(addable)}</optgroup>}
                </Select>
            </FormField>
            {outsider && (
                <AddToTeam
                    id={`${id}-add_to_team`}
                    person={outsider}
                    checked={addToTeam}
                    onChange={(checked) => onChange(value, checked)}
                />
            )}
        </div>
    );
}

const WAITING: Record<CasePeople['state'], string | undefined> = {
    'no-case': 'Escolha antes o processo',
    loading: 'Carregando…',
    failed: 'Não foi possível carregar',
    ready: undefined,
};

function Failed({ retry }: { retry: () => void }) {
    return (
        <p role="alert" className="mt-1.5 flex flex-wrap items-center gap-x-2 text-sm text-danger">
            Não foi possível carregar as pessoas deste processo.
            <Button variant="ghost" size="sm" onClick={retry}>
                Tentar de novo
            </Button>
        </p>
    );
}

type CasePickerProps = PickerProps & {
    caseId: string | number | null;
    purpose?: Purpose;
    /** Who answers for it now: they stay on offer after losing access, until someone else is chosen. */
    holder?: Person | null;
};

/** The present holder, when the list from the server does not have them. */
function keptHolder(state: CasePeople['state'], people: People, holder?: Person | null) {
    if (!holder || state === 'no-case' || has(people.eligible, String(holder.id))) return null;
    return { id: holder.id, label: state === 'ready' ? `${holder.name} (sem acesso ao processo)` : holder.name };
}

/**
 * Who answers for a deadline, a hearing or an examination of a case. Only people who can see the case are offered;
 * a choice made for another case is dropped.
 */
export function AssigneePicker({ caseId, purpose = 'deadline', holder, ...props }: CasePickerProps) {
    const { state, people, retry } = useCasePeople(caseId, purpose);
    const { value, onChange } = props;
    const kept = keptHolder(state, people, holder);
    const offered = has(people.eligible, value) || has(people.addable, value) || String(kept?.id) === value;
    const drop = value !== '' && state !== 'loading' && !offered;

    useEffect(() => {
        if (drop) onChange('', false);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [drop]);

    return (
        <div>
            <PeopleSelect
                {...props}
                people={people}
                current={kept}
                disabled={state !== 'ready'}
                placeholder={WAITING[state] ?? props.placeholder}
            />
            {state === 'failed' && <Failed retry={retry} />}
        </div>
    );
}
