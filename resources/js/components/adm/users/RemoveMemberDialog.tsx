import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { countOf, teamText, type WorkKind } from '../../../i18n/team';
import { Button, Dialog, FormField, Select } from '../../ui';
import { errorText, mutedText } from '../AdmUi';
import type { MemberRow } from './model';
import { type OpenWork, type OpenWorkState, useOpenWork } from './useOpenWork';

const text = teamText.removal;
const FORM_ID = 'remove-member-form';
const KINDS = Object.keys(teamText.work) as WorkKind[];
const NOBODY = 'ninguem';

type Answers = Record<WorkKind, string>;

const unanswered = Object.fromEntries(KINDS.map((kind) => [kind, ''])) as Answers;

/** A deadline always needs a person; other work may stay without one. */
function choices(kind: WorkKind, work: OpenWork) {
    const people = work.successors
        .filter((person) => person.kinds.includes(kind))
        .map((person) => ({ value: String(person.user_id), label: person.name }));
    return kind === 'deadlines' ? people : [...people, { value: NOBODY, label: teamText.nobody }];
}

type FieldProps = { kind: WorkKind; work: OpenWork; value: string; error?: string; onChange: (value: string) => void };

function SuccessorField({ kind, work, value, error, onChange }: FieldProps) {
    const options = choices(kind, work);
    return (
        <FormField
            id={`hand-over-${kind}`}
            label={`${teamText.work[kind].label} (${work.counts[kind]})`}
            hint={kind === 'cases' ? text.givesAccess : undefined}
            error={error ?? (options.length === 0 ? teamText.noSuccessor : undefined)}
        >
            <Select
                required
                placeholder={teamText.choose}
                options={options}
                value={value}
                onChange={(e) => onChange(e.target.value)}
            />
        </FormField>
    );
}

/** While the numbers load, or when they did not. */
function Waiting({ state }: { state: OpenWorkState }) {
    if (!state.failed) {
        return (
            <p role="status" className={mutedText}>
                {teamText.loading}
            </p>
        );
    }
    return (
        <div role="alert" className="flex flex-wrap items-center gap-3">
            <p className={errorText}>{teamText.loadFailed}</p>
            <Button variant="secondary" size="sm" onClick={state.reload}>
                {teamText.tryAgain}
            </Button>
        </div>
    );
}

function useHandOver(member: MemberRow, leaving: boolean, onClose: () => void) {
    const state = useOpenWork(member.id, true);
    const form = useForm<Answers & { member?: string }>(unanswered);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        // New work may have come in meanwhile: the server refuses, and the numbers are read again.
        const options = { preserveScroll: true, onSuccess: onClose, onError: state.reload };
        if (leaving) form.delete(`/adm/users/${member.id}`, options);
        else form.post(`/adm/users/${member.id}/trabalho`, options);
    };
    return { state, form, submit };
}

type HandOverForm = ReturnType<typeof useHandOver>['form'];

function Questions({ work, form }: { work: OpenWork; form: HandOverForm }) {
    const kinds = KINDS.filter((kind) => work.counts[kind]);
    if (kinds.length === 0) return <p className="text-sm text-foreground">{text.nothingOpen}</p>;
    return (
        <fieldset className="flex flex-col gap-4">
            <legend className="mb-1 font-medium text-foreground">{text.handOver}</legend>
            <p className={mutedText}>{text.handOverHint}</p>
            {kinds.map((kind) => (
                <SuccessorField
                    key={kind}
                    kind={kind}
                    work={work}
                    value={form.data[kind]}
                    error={form.errors[kind]}
                    onChange={(value) => form.setData(kind, value)}
                />
            ))}
        </fieldset>
    );
}

type FooterProps = { confirm: string; ready: boolean; form: HandOverForm; gone: boolean; onClose: () => void };

function Footer({ confirm, ready, form, gone, onClose }: FooterProps) {
    return (
        <>
            <Button variant="secondary" onClick={onClose} disabled={form.processing}>
                {teamText.cancel}
            </Button>
            <Button
                type="submit"
                form={FORM_ID}
                variant={gone ? 'primary' : 'danger'}
                disabled={!ready}
                loading={form.processing}
            >
                {confirm}
            </Button>
        </>
    );
}

type Props = {
    member: MemberRow;
    onClose: () => void;
    /** The person left before and only their work is handed over now. */
    alreadyGone?: boolean;
};

/** Removes a member after somebody was chosen for every kind of their open work. */
export function RemoveMemberDialog({ member, onClose, alreadyGone = false }: Props) {
    const { state, form, submit } = useHandOver(member, !alreadyGone, onClose);
    const { work } = state;
    const words = alreadyGone ? teamText.leftWork : text;
    return (
        <Dialog
            open
            onClose={onClose}
            busy={form.processing}
            closeOnBackdrop={false}
            title={words.title(member.name)}
            description={words.description}
            footer={
                <Footer
                    confirm={words.confirm}
                    ready={Boolean(work)}
                    form={form}
                    gone={alreadyGone}
                    onClose={onClose}
                />
            }
        >
            <form id={FORM_ID} onSubmit={submit} className="flex flex-col gap-4">
                {work ? <Questions work={work} form={form} /> : <Waiting state={state} />}
                {!alreadyGone && <p className={mutedText}>{text.alsoEnds}</p>}
                {work && !work.sees_all_cases && <p className={mutedText}>{teamText.partial}</p>}
                {form.errors.member && (
                    <p role="alert" className={errorText}>
                        {form.errors.member}
                    </p>
                )}
            </form>
        </Dialog>
    );
}

/** One line for the suspension: what stays with the person. */
export function OpenWorkNote({ member }: { member: MemberRow }) {
    const { work, failed } = useOpenWork(member.id, true);
    if (failed) return <p className={mutedText}>{teamText.loadFailed}</p>;
    if (!work) return <p className={mutedText}>{teamText.loading}</p>;
    const parts = KINDS.flatMap((kind) => (work.counts[kind] ? [countOf(kind, work.counts[kind])] : []));
    return (
        <p role="status" className="max-w-64 text-right text-xs text-foreground-muted">
            {parts.length ? teamText.suspension.stays(parts.join(', ')) : teamText.suspension.nothingOpen}{' '}
            {!work.sees_all_cases && teamText.partial}
        </p>
    );
}
