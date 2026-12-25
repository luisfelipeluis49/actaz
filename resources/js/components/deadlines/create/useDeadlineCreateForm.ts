import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { useEffect, useState, type FormEvent } from 'react';

import { UNITS } from '../DeadlineFields';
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
    PRESETS,
    triggerOptions,
} from './options';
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

function presetChooser(setPreset: (value: string) => void, setData: SetData) {
    return (value: string) => {
        setPreset(value);
        const chosen = PRESETS.find((p) => p.value === value);
        if (!chosen) {
            return;
        }
        setData((current) => ({
            ...current,
            kind: 'substantive',
            substantive_nature: 'judicial',
            unit: chosen.unit,
            length: chosen.length,
            doubled_reason: '',
            alternate_trigger_kind: '',
            alternate_trigger_date: '',
            title: current.title === '' ? chosen.title : current.title,
        }));
    };
}

/** Another kind than the template's: the form no longer follows that template. */
function kindSetter(setPreset: (value: string) => void, setData: SetData) {
    return (kind: string) => {
        setPreset('');
        setData((current) => ({
            ...current,
            kind,
            unit: UNITS[kind][0].value,
            doubled_reason: kind === 'procedural' ? current.doubled_reason : '',
        }));
    };
}

/** State, derived court rules, live preview and submit of the "Novo prazo" form. */
export function useDeadlineCreateForm(cases: CaseOption[]) {
    const form = useForm<CreateData>(initialCreateData(cases));
    const { data, setData } = form;
    const [preset, setPreset] = useState('');

    const selectedCase = cases.find((c) => String(c.id) === data.legal_case_id);
    const effectiveCourt = data.court_ref !== '' ? data.court_ref : (selectedCase?.court_ref ?? null);
    const stf = isStfCode(effectiveCourt);
    // At the STF the portal only counts for a party with the personal-intimation prerogative (H2).
    const offersPortal =
        data.kind === 'procedural' && GAZETTE.includes(data.trigger_kind) && (!stf || data.personal_intimation);
    useStfTriggerGuard(stf, data, setData);
    const missing = missingForPreview(data);
    const live = useLivePreview(missing === null ? createPreviewUrl(data, offersPortal) : null);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => createPayload(values, offersPortal, stf));
        form.post('/erp/juridico/prazos');
    };

    return {
        form,
        preset,
        choosePreset: presetChooser(setPreset, setData),
        setKind: kindSetter(setPreset, setData),
        selectedCase,
        court: effectiveCourt,
        stf,
        triggers: triggerOptions(stf, data.personal_intimation),
        offersPortal,
        missing,
        live,
        submit,
    };
}

export type DeadlineCreateForm = ReturnType<typeof useDeadlineCreateForm>;
