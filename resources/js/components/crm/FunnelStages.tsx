import { Form, router } from '@inertiajs/react';
import { useState } from 'react';
import { funnelText as text } from '../../i18n/crm';
import { CrmField, crmButton, crmField } from './Fields';

export interface Stage {
    id: number;
    name: string;
    kind: 'open' | 'won' | 'lost';
    lawyer_only: boolean;
}

const stagesPath = '/erp/crm/funil/etapas';
const actionClass = 'rounded px-2 py-1 text-sm text-slate-800 underline underline-offset-2 disabled:opacity-50';

export default function FunnelStages({ stages }: { stages: Stage[] }) {
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');
    const [processing, setProcessing] = useState(false);
    const open = stages.filter((stage) => stage.kind === 'open');

    function changeStage(id: number, direction?: 'earlier' | 'later') {
        setNotice('');
        setError('');
        setProcessing(true);
        const options = {
            preserveScroll: true,
            onSuccess: () => setNotice(text.stageSaved),
            onError: (errors: Record<string, string>) => setError(Object.values(errors).join(' ')),
            onFinish: () => setProcessing(false),
        };
        if (direction) {
            router.patch(`${stagesPath}/${id}/posicao`, { direction }, options);
        } else {
            router.delete(`${stagesPath}/${id}`, options);
        }
    }

    return (
        <details className="max-w-2xl rounded-lg border border-slate-300 bg-white px-4 py-3">
            <summary className="cursor-pointer text-sm font-medium">{text.stageSettings}</summary>
            <ul className="mt-3 divide-y divide-slate-200">
                {stages.map((stage, index) => (
                    <li key={stage.id} className="space-y-2 py-3">
                        <Form
                            action={`${stagesPath}/${stage.id}`}
                            method="patch"
                            options={{ preserveScroll: true }}
                            errorBag={`stage-${stage.id}`}
                            className="flex flex-wrap items-end gap-2"
                            onStart={() => setNotice('')}
                            onSuccess={() => setNotice(text.stageSaved)}
                        >
                            {({ errors, processing: saving }) => (
                                <>
                                    <CrmField
                                        id={`stage-name-${stage.id}`}
                                        label={`${text.stageName} · ${stage.name}`}
                                        error={errors.name}
                                    >
                                        <input
                                            id={`stage-name-${stage.id}`}
                                            name="name"
                                            className={crmField}
                                            defaultValue={stage.name}
                                            required
                                            maxLength={80}
                                            aria-invalid={Boolean(errors.name)}
                                            aria-describedby={errors.name ? `stage-name-${stage.id}-error` : undefined}
                                        />
                                    </CrmField>
                                    <button type="submit" className={crmButton} disabled={saving}>
                                        {text.rename}
                                    </button>
                                </>
                            )}
                        </Form>
                        {stage.kind === 'open' && (
                            <div className="flex flex-wrap gap-1">
                                <button
                                    type="button"
                                    className={actionClass}
                                    disabled={processing || index === 0}
                                    aria-label={`${text.earlier} · ${stage.name}`}
                                    onClick={() => changeStage(stage.id, 'earlier')}
                                >
                                    {text.earlier}
                                </button>
                                <button
                                    type="button"
                                    className={actionClass}
                                    disabled={processing || index === open.length - 1}
                                    aria-label={`${text.later} · ${stage.name}`}
                                    onClick={() => changeStage(stage.id, 'later')}
                                >
                                    {text.later}
                                </button>
                                <button
                                    type="button"
                                    className={actionClass}
                                    disabled={processing || open.length === 1}
                                    aria-label={`${text.removeStage} · ${stage.name}`}
                                    onClick={() => changeStage(stage.id)}
                                >
                                    {text.removeStage}
                                </button>
                            </div>
                        )}
                    </li>
                ))}
            </ul>
            <Form
                action={stagesPath}
                method="post"
                options={{ preserveScroll: true }}
                resetOnSuccess
                errorBag="stage-create"
                className="mt-3 flex flex-wrap items-end gap-2"
                onStart={() => setNotice('')}
                onSuccess={() => setNotice(text.stageSaved)}
            >
                {({ errors, processing: saving }) => (
                    <>
                        <CrmField id="new-stage-name" label={text.newStage} error={errors.name}>
                            <input
                                id="new-stage-name"
                                name="name"
                                className={crmField}
                                required
                                maxLength={80}
                                aria-invalid={Boolean(errors.name)}
                                aria-describedby={errors.name ? 'new-stage-name-error' : undefined}
                            />
                        </CrmField>
                        <button type="submit" className={crmButton} disabled={saving}>
                            {text.addStage}
                        </button>
                    </>
                )}
            </Form>
            <p role="status" className="mt-2 text-sm text-slate-700">
                {notice}
            </p>
            {error && (
                <p role="alert" className="mt-2 text-sm text-red-700">
                    {error}
                </p>
            )}
        </details>
    );
}
