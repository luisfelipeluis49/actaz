import { Form, router } from '@inertiajs/react';
import { useState } from 'react';

import { Button, FormField, Input, Notice, Textarea, useConfirm } from '@/components/ui';

import { formatIsoDateBR } from '../../../i18n/cases';
import FormFromButton, { FormEnd } from './FormFromButton';
import PanelBlock from './PanelBlock';

/** The question asked before a case whose secrecy was lifted becomes visible to the whole firm (#81 F6). */
export const RELEASE_QUESTION = 'Deseja liberar este processo para todo o escritório?';

/** Asks before the release. `refused` is the reason of the server for not doing it. */
function useRelease(caseId: number) {
    const confirm = useConfirm();
    const [refused, setRefused] = useState<string | null>(null);
    const release = async () => {
        const sure = await confirm({
            title: RELEASE_QUESTION,
            description: 'Todas as pessoas do escritório com acesso a processos passam a ver este.',
            confirmLabel: 'Sim, liberar',
        });
        if (!sure) return;
        setRefused(null);
        router.post(
            `/erp/juridico/cases/${caseId}/liberacao`,
            { confirm: true },
            {
                preserveScroll: true,
                preserveState: 'errors',
                onError: (errors) => setRefused(errors.confirm ?? Object.values(errors)[0] ?? null),
            },
        );
    };
    return { release, refused };
}

/** After the decision was recorded: releases the case to the whole firm, once somebody confirms it. */
function LiftedRelease({ caseId, liftedOn }: { caseId: number; liftedOn: string }) {
    const { release, refused } = useRelease(caseId);
    return (
        <>
            {refused && (
                <Notice tone="danger" role="alert" className="mb-3">
                    {refused}
                </Notice>
            )}
            <Notice
                tone="info"
                action={
                    <Button variant="secondary" size="sm" onClick={release}>
                        Liberar para o escritório
                    </Button>
                }
            >
                Sigilo levantado por decisão de {formatIsoDateBR(liftedOn)}. O processo continua visível só para os
                membros autorizados e os administradores até ser liberado.
            </Notice>
        </>
    );
}

function LiftForm({ caseId, onDone }: { caseId: number; onDone: () => void }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/levantamento-sigilo`}
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={onDone}
            className="space-y-4"
        >
            {({ errors, processing }) => (
                <>
                    <FormField
                        id="case-lift-lifted_on"
                        label="Data da decisão"
                        error={errors.lifted_on}
                        required
                        className="max-w-48"
                    >
                        <Input name="lifted_on" type="date" />
                    </FormField>
                    <FormField id="case-lift-decision" label="Decisão" error={errors.decision} required>
                        <Textarea name="decision" rows={3} maxLength={2000} />
                    </FormField>
                    <FormEnd onCancel={onDone}>
                        <Button type="submit" size="sm" loading={processing} loadingLabel="Registrando…">
                            Registrar levantamento
                        </Button>
                    </FormEnd>
                </>
            )}
        </Form>
    );
}

/** Records the lifting (date and decision), then asks before releasing the case to the firm (#105). */
export default function SecrecyLifting({ caseId, liftedOn }: { caseId: number; liftedOn: string | null }) {
    return (
        <PanelBlock title="Levantamento do sigilo">
            {liftedOn ? (
                <LiftedRelease caseId={caseId} liftedOn={liftedOn} />
            ) : (
                <FormFromButton
                    button="Levantar o sigilo"
                    form={(close) => <LiftForm caseId={caseId} onDone={close} />}
                >
                    Registre a decisão que levantou o segredo de justiça. Depois disso, você ainda precisará confirmar a
                    liberação do processo para o escritório.
                </FormFromButton>
            )}
        </PanelBlock>
    );
}
