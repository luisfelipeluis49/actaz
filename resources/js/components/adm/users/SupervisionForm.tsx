import { Form } from '@inertiajs/react';

import { supervisionText as supervision } from '../../../i18n/crm';
import { Button, Select } from '../../ui';
import { errorText, labelClass } from '../AdmUi';
import type { MemberRow } from './model';

const KIND_OPTIONS = Object.entries(supervision.kinds).map(([value, label]) => ({ value, label }));

type FieldErrors = { supervision_kind?: string; supervisor_membership_id?: string };

type FieldsProps = {
    member: MemberRow;
    candidates: MemberRow[];
    processing: boolean;
    errors: FieldErrors;
};

function SupervisionError({ id, message }: { id: string; message: string }) {
    return (
        <p id={id} role="alert" className={errorText}>
            {message}
        </p>
    );
}

/**
 * Both selects share one error paragraph (`supervision-error-{id}`): the server reports a single
 * supervision error for the pair, so it is linked from each control.
 */
function SupervisionFields({ member, candidates, processing, errors }: FieldsProps) {
    const error = errors.supervision_kind || errors.supervisor_membership_id;
    const errorId = `supervision-error-${member.id}`;
    const aria = { 'aria-describedby': error ? errorId : undefined };
    return (
        <>
            <label htmlFor={`kind-${member.id}`} className={labelClass}>
                {supervision.kind}
            </label>
            <Select
                key={`kind-${member.supervision_kind}`}
                id={`kind-${member.id}`}
                name="supervision_kind"
                defaultValue={member.supervision_kind ?? ''}
                aria-invalid={Boolean(errors.supervision_kind)}
                {...aria}
                options={KIND_OPTIONS}
            />
            <label htmlFor={`supervisor-${member.id}`} className={labelClass}>
                {supervision.supervisor}
            </label>
            <Select
                key={`supervisor-${member.supervisor_membership_id}`}
                id={`supervisor-${member.id}`}
                name="supervisor_membership_id"
                defaultValue={member.supervisor_membership_id ?? ''}
                aria-invalid={Boolean(errors.supervisor_membership_id)}
                {...aria}
                placeholder={supervision.noSupervisor}
                options={candidates.map((candidate) => ({ value: String(candidate.id), label: candidate.name }))}
            />
            {error && <SupervisionError id={errorId} message={error} />}
            <Button type="submit" variant="secondary" loading={processing}>
                {supervision.save}
            </Button>
        </>
    );
}

/** Supervision kind and supervisor of an intern or supervised lawyer (RBAC supervision). */
export function SupervisionForm({ member, candidates }: { member: MemberRow; candidates: MemberRow[] }) {
    return (
        <Form
            aria-label={`${supervision.kind} · ${member.name}`}
            method="patch"
            action={`/adm/users/${member.id}`}
            className="mt-3 grid min-w-48 gap-2"
            errorBag={`supervision-${member.id}`}
            options={{ preserveScroll: true }}
            transform={(data) => ({
                ...data,
                profile_id: member.profile_id,
                revision: member.revision,
                supervisor_membership_id: data.supervisor_membership_id ? Number(data.supervisor_membership_id) : null,
            })}
        >
            {({ processing, errors }) => (
                <SupervisionFields member={member} candidates={candidates} processing={processing} errors={errors} />
            )}
        </Form>
    );
}
