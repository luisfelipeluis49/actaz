import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Field, Modal, buttonClass, controlClass, describedBy } from '../agenda/ui';
import { hearingModeLabels, hearingStatusLabels, hearingStrings as t, hearingTypeLabels } from '../../i18n/hearings';
import type { CaseOption, HearingView, MemberOption } from './types';

interface Props {
    hearing: HearingView | null;
    /** Fixed case (dossier) or `null` to let the user pick one from `cases`. */
    caseId: number | null;
    cases?: CaseOption[];
    members: MemberOption[];
    onClose: () => void;
}

/** Create (`hearing === null`) or edit a hearing. Times are São Paulo wall-clock times. */
export default function HearingDialog({ hearing, caseId, cases = [], members, onClose }: Props) {
    const form = useForm({
        legal_case_id: String(hearing?.legal_case_id ?? caseId ?? ''),
        hearing_type: hearing?.hearing_type ?? 'conciliation',
        starts_at: hearing?.starts_local ?? '',
        ends_at: hearing?.ends_local ?? '',
        mode: hearing?.mode ?? 'virtual',
        location: hearing?.location ?? '',
        link: hearing?.link ?? '',
        status: hearing?.status ?? 'scheduled',
        responsible_user_id: hearing?.responsible_user_id ? String(hearing.responsible_user_id) : '',
        outcome_notes: hearing?.outcome_notes ?? '',
    });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        const options = { preserveScroll: true, onSuccess: onClose };
        if (hearing) {
            form.put(`/erp/juridico/audiencias/${hearing.id}`, options);
        } else {
            form.post('/erp/juridico/audiencias', options);
        }
    };

    const destroy = () => {
        if (hearing && window.confirm(t.confirmDeleteHearing)) {
            router.delete(`/erp/juridico/audiencias/${hearing.id}`, { preserveScroll: true, onSuccess: onClose });
        }
    };

    return (
        <Modal open titleId="hearing-dialog-title" title={hearing ? t.editHearing : t.newHearing} onClose={onClose}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                {caseId === null && (
                    <Field id="hearing-case" label={`${t.fields.case}*`} error={errors.legal_case_id}>
                        <select
                            id="hearing-case"
                            className={controlClass}
                            value={data.legal_case_id}
                            onChange={(e) => setData('legal_case_id', e.target.value)}
                            aria-invalid={errors.legal_case_id ? true : undefined}
                            aria-describedby={describedBy('hearing-case', errors.legal_case_id)}
                        >
                            <option value="">{t.selectCase}</option>
                            {cases.map((legalCase) => (
                                <option key={legalCase.id} value={legalCase.id}>
                                    {legalCase.case_number
                                        ? `${legalCase.case_number} — ${legalCase.title}`
                                        : legalCase.title}
                                </option>
                            ))}
                        </select>
                    </Field>
                )}

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="hearing-type" label={`${t.fields.hearingType}*`} error={errors.hearing_type}>
                        <select
                            id="hearing-type"
                            className={controlClass}
                            value={data.hearing_type}
                            onChange={(e) => setData('hearing_type', e.target.value)}
                            aria-invalid={errors.hearing_type ? true : undefined}
                            aria-describedby={describedBy('hearing-type', errors.hearing_type)}
                        >
                            {Object.entries(hearingTypeLabels).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field id="hearing-status" label={`${t.fields.status}*`} error={errors.status}>
                        <select
                            id="hearing-status"
                            className={controlClass}
                            value={data.status}
                            onChange={(e) => setData('status', e.target.value)}
                            aria-invalid={errors.status ? true : undefined}
                            aria-describedby={describedBy('hearing-status', errors.status)}
                        >
                            {Object.entries(hearingStatusLabels).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </Field>
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field
                        id="hearing-starts-at"
                        label={`${t.fields.startsAt}*`}
                        error={errors.starts_at}
                        hint={t.timezoneHint}
                    >
                        <input
                            id="hearing-starts-at"
                            type="datetime-local"
                            className={controlClass}
                            value={data.starts_at}
                            onChange={(e) => setData('starts_at', e.target.value)}
                            required
                            aria-invalid={errors.starts_at ? true : undefined}
                            aria-describedby={describedBy('hearing-starts-at', errors.starts_at, t.timezoneHint)}
                        />
                    </Field>
                    <Field id="hearing-ends-at" label={t.fields.endsAt} error={errors.ends_at}>
                        <input
                            id="hearing-ends-at"
                            type="datetime-local"
                            className={controlClass}
                            value={data.ends_at}
                            onChange={(e) => setData('ends_at', e.target.value)}
                            aria-invalid={errors.ends_at ? true : undefined}
                            aria-describedby={describedBy('hearing-ends-at', errors.ends_at)}
                        />
                    </Field>
                </div>

                <Field id="hearing-mode" label={`${t.fields.mode}*`} error={errors.mode} hint={t.fields.modeHint}>
                    <select
                        id="hearing-mode"
                        className={controlClass}
                        value={data.mode}
                        onChange={(e) => setData('mode', e.target.value)}
                        aria-invalid={errors.mode ? true : undefined}
                        aria-describedby={describedBy('hearing-mode', errors.mode, t.fields.modeHint)}
                    >
                        {Object.entries(hearingModeLabels).map(([value, label]) => (
                            <option key={value} value={value}>
                                {label}
                            </option>
                        ))}
                    </select>
                </Field>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="hearing-location" label={t.fields.location} error={errors.location}>
                        <input
                            id="hearing-location"
                            className={controlClass}
                            value={data.location}
                            onChange={(e) => setData('location', e.target.value)}
                            maxLength={500}
                            aria-invalid={errors.location ? true : undefined}
                            aria-describedby={describedBy('hearing-location', errors.location)}
                        />
                    </Field>
                    <Field id="hearing-link" label={t.fields.link} error={errors.link}>
                        <input
                            id="hearing-link"
                            type="url"
                            className={controlClass}
                            value={data.link}
                            onChange={(e) => setData('link', e.target.value)}
                            maxLength={500}
                            aria-invalid={errors.link ? true : undefined}
                            aria-describedby={describedBy('hearing-link', errors.link)}
                        />
                    </Field>
                </div>

                <Field id="hearing-responsible" label={t.fields.responsible} error={errors.responsible_user_id}>
                    <select
                        id="hearing-responsible"
                        className={controlClass}
                        value={data.responsible_user_id}
                        onChange={(e) => setData('responsible_user_id', e.target.value)}
                        aria-invalid={errors.responsible_user_id ? true : undefined}
                        aria-describedby={describedBy('hearing-responsible', errors.responsible_user_id)}
                    >
                        <option value="">{t.noResponsible}</option>
                        {members.map((member) => (
                            <option key={member.id} value={member.id}>
                                {member.name}
                            </option>
                        ))}
                    </select>
                </Field>

                <Field id="hearing-outcome" label={t.fields.outcomeNotes} error={errors.outcome_notes}>
                    <textarea
                        id="hearing-outcome"
                        className={controlClass}
                        rows={3}
                        value={data.outcome_notes}
                        onChange={(e) => setData('outcome_notes', e.target.value)}
                        aria-invalid={errors.outcome_notes ? true : undefined}
                        aria-describedby={describedBy('hearing-outcome', errors.outcome_notes)}
                    />
                </Field>

                <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
                    <div>
                        {hearing && (
                            <button type="button" className={buttonClass.danger} onClick={destroy}>
                                Excluir
                            </button>
                        )}
                    </div>
                    <div className="flex gap-2">
                        <button type="button" className={buttonClass.secondary} onClick={onClose}>
                            Cancelar
                        </button>
                        <button type="submit" className={buttonClass.primary} disabled={processing}>
                            Salvar
                        </button>
                    </div>
                </div>
            </form>
        </Modal>
    );
}
