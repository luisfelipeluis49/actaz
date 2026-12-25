import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useState } from 'react';

import {
    type CaseOption,
    createPayload,
    createPreviewUrl,
    type CreateData,
    GAZETTE,
    initialCreateData,
    isStfCode,
    missingForPreview,
    PORTAL,
    triggerOptions,
    withCase,
    withFormKind,
} from './options';
import { PRESETS, presetsFor } from './presets';
import { useLivePreview } from './useLivePreview';

type SetData = InertiaFormProps<CreateData>['setData'];

/** H3 (#104): an STF case starts from the publication ("DJ do dia"); portal triggers need the prerogative (H2). */
function useStfTriggerGuard(stf: boolean, data: CreateData, setData: SetData) {
    useEffect(() => {
        if (stf && data.trigger_kind === 'availability') {
            setData('trigger_kind', 'publication');
        }
        if (stf && !data.personal_intimation && PORTAL.includes(data.trigger_kind)) {
            setData('trigger_kind', 'publication');
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [stf, data.personal_intimation]);
}

/** A date typed for another start is not the date of this one. */
function withTrigger(current: CreateData, trigger?: string): CreateData {
    if (!trigger || trigger === current.trigger_kind) return current;
    return { ...current, trigger_kind: trigger, trigger_date: '' };
}

function presetChooser(setPreset: (value: string) => void, setData: SetData) {
    return (value: string) => {
        setPreset(value);
        const chosen = PRESETS.find((p) => p.value === value);
        if (!chosen) {
            return;
        }
        setData((current) => ({
            ...withTrigger(withFormKind(current, chosen.kind), chosen.trigger),
            substantive_nature: 'judicial',
            unit: chosen.unit,
            length: chosen.length,
            title: current.title === '' ? chosen.title : current.title,
        }));
    };
}

/** Another kind than the template's: the form no longer follows that template. */
function kindSetter(setPreset: (value: string) => void, setData: SetData) {
    return (kind: string) => {
        setPreset('');
        setData((current) => withFormKind(current, kind));
    };
}

/**
 * The kind of count follows the area of the case until the person chooses one: a civil count in a criminal case gives
 * a date that is too late (#519).
 */
function caseChooser(cases: CaseOption[], follows: boolean, setPreset: (value: string) => void, setData: SetData) {
    return (id: string) => {
        const chosen = cases.find((c) => String(c.id) === id);
        const kind = chosen?.criminal ? 'criminal' : 'procedural';
        if (follows) setPreset('');
        setData((current) => withCase(follows ? withFormKind(current, kind) : current, id));
    };
}

/** The template, the kind and the case: each may change the others, but never what the person chose. */
function useKindOfCount(cases: CaseOption[], setData: SetData) {
    const [preset, setPreset] = useState('');
    const [chosen, setChosen] = useState(false);
    const setKind = kindSetter(setPreset, setData);
    const choosePreset = presetChooser(setPreset, setData);
    return {
        preset,
        choosePreset: (value: string) => {
            if (value !== '') setChosen(true);
            choosePreset(value);
        },
        setKind: (kind: string) => {
            setChosen(true);
            setKind(kind);
        },
        chooseCase: caseChooser(cases, !chosen, setPreset, setData),
    };
}

/** The facts of a deadline: state, derived court rules and live preview. "Novo prazo" and "Corrigir prazo" share it. */
export function useDeadlineFacts(cases: CaseOption[], initial: CreateData, deadlineId?: number) {
    const form = useForm<CreateData>(initial);
    const { data, setData } = form;
    const kind = useKindOfCount(cases, setData);

    const selectedCase = cases.find((c) => String(c.id) === data.legal_case_id);
    const effectiveCourt = data.court_ref || data.case_place || selectedCase?.court_ref || null;
    const stf = isStfCode(effectiveCourt);
    // At the STF the portal only counts for a party with the personal-intimation prerogative (H2).
    const offersPortal =
        data.kind !== 'substantive' && GAZETTE.includes(data.trigger_kind) && (!stf || data.personal_intimation);
    useStfTriggerGuard(stf, data, setData);
    const asksPlace = Boolean(selectedCase?.asks_place) && data.court_ref === '';
    /** An answer to a question that is no longer on screen counts for nothing. */
    const shown = (values: CreateData) => (asksPlace ? values : { ...values, case_place: '' });
    const missing = missingForPreview(data);
    const live = useLivePreview(missing === null ? createPreviewUrl(shown(data), offersPortal, deadlineId) : null);

    return {
        form,
        ...kind,
        presets: presetsFor(data.kind, effectiveCourt),
        selectedCase,
        court: effectiveCourt,
        asksPlace,
        stf,
        triggers: triggerOptions(stf, data.personal_intimation, data.kind),
        offersPortal,
        missing,
        live,
        payload: (values: CreateData) => createPayload(shown(values), offersPortal, stf),
    };
}

export type DeadlineFactsForm = ReturnType<typeof useDeadlineFacts>;

/** "Novo prazo", for the case it was opened from, if any. */
export function useDeadlineCreateForm(cases: CaseOption[], caseId: number | null) {
    const criminal = cases.find(({ id }) => id === caseId)?.criminal ?? false;
    const f = useDeadlineFacts(cases, initialCreateData(caseId, criminal));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        f.form.transform(f.payload);
        f.form.post('/erp/juridico/prazos');
    };
    return { ...f, submit };
}
