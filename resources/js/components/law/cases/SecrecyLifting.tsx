import { Form, router } from '@inertiajs/react';
import { useState } from 'react';

import { Button, FormField, Input, Textarea } from '@/components/ui';

import { formatIsoDateBR } from '../../../i18n/cases';

/** The question asked before a case whose secrecy was lifted becomes visible to the whole firm (#81 F6). */
export const RELEASE_QUESTION = 'Deseja liberar este processo para todo o escritório?';

export const sectionLabelClass = 'text-xs font-medium tracking-wider text-foreground-muted uppercase';

function ReleaseConfirmation({ caseId, onCancel }: { caseId: number; onCancel: () => void }) {
    const release = () =>
        router.post(`/erp/juridico/cases/${caseId}/liberacao`, { confirm: true }, { preserveScroll: true });
    return (
        <div role="alertdialog" aria-labelledby="case-release-question" className="mt-2">
            <p id="case-release-question" className="text-sm font-medium text-foreground">
                {RELEASE_QUESTION}
            </p>
            <div className="mt-2 flex gap-2">
                <Button size="sm" autoFocus onClick={release}>
                    Sim, liberar
                </Button>
                <Button variant="secondary" size="sm" onClick={onCancel}>
                    Cancelar
                </Button>
            </div>
        </div>
    );
}

/** After the decision was recorded: asks before releasing the case to the whole firm. */
function LiftedRelease({ caseId, liftedOn }: { caseId: number; liftedOn: string }) {
    const [confirming, setConfirming] = useState(false);
    return (
        <div className="mt-3 rounded-control border border-border bg-info-subtle p-3">
            <p className="text-xs text-info-emphasis">
                Sigilo levantado por decisão de {formatIsoDateBR(liftedOn)}. O processo continua visível só para os
                membros autorizados e os administradores até ser liberado.
            </p>
            {confirming ? (
                <ReleaseConfirmation caseId={caseId} onCancel={() => setConfirming(false)} />
            ) : (
                <Button variant="secondary" size="sm" className="mt-2" onClick={() => setConfirming(true)}>
                    Liberar para o escritório
                </Button>
            )}
        </div>
    );
}

function LiftFields({ errors, processing }: { errors: Record<string, string>; processing: boolean }) {
    return (
        <>
            <h3 className={sectionLabelClass}>Levantar o sigilo</h3>
            <p id="case-lift-hint" className="text-xs text-foreground-muted">
                Registre a decisão que levantou o segredo de justiça. Depois disso, você ainda precisará confirmar a
                liberação do processo para o escritório.
            </p>
            <FormField id="case-lift-lifted_on" label="Data da decisão" error={errors.lifted_on}>
                <Input
                    name="lifted_on"
                    type="date"
                    required
                    aria-describedby={errors.lifted_on ? undefined : 'case-lift-hint'}
                />
            </FormField>
            <FormField id="case-lift-decision" label="Decisão" error={errors.decision}>
                <Textarea name="decision" rows={3} required maxLength={2000} />
            </FormField>
            <div>
                <Button type="submit" size="sm" disabled={processing}>
                    Registrar levantamento
                </Button>
            </div>
        </>
    );
}

/** Records the lifting (date and decision), then asks before releasing the case to the firm (#105). */
export default function SecrecyLifting({ caseId, liftedOn }: { caseId: number; liftedOn: string | null }) {
    if (liftedOn) {
        return <LiftedRelease caseId={caseId} liftedOn={liftedOn} />;
    }
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/levantamento-sigilo`}
            method="post"
            options={{ preserveScroll: true }}
            className="mt-3 grid gap-2 rounded-control border border-border p-3"
        >
            {({ errors, processing }) => <LiftFields errors={errors} processing={processing} />}
        </Form>
    );
}
