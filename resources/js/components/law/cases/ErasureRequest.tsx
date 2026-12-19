import { Form } from '@inertiajs/react';

import { Button, FormField, Input } from '@/components/ui';

import { formatIsoDateBR } from '../../../i18n/cases';
import { sectionLabelClass } from './SecrecyLifting';

function retentionText(retentionUntil: string | null): string {
    return retentionUntil
        ? `Os dados do processo são conservados até ${formatIsoDateBR(retentionUntil)} (5 anos após o arquivamento definitivo) para o exercício regular de direitos (LGPD, art. 7º, VI). Pedidos recebidos antes disso são recusados, e a recusa fica registrada.`
        : 'Enquanto o processo não for arquivado definitivamente, os dados são conservados para o exercício regular de direitos (LGPD, art. 7º, VI); o prazo de 5 anos começa no arquivamento. Pedidos de eliminação são recusados, e a recusa fica registrada.';
}

/** A data subject's erasure request on the case's data (LGPD, #105). */
export default function ErasureRequest({ caseId, retentionUntil }: { caseId: number; retentionUntil: string | null }) {
    return (
        <div className="mt-6">
            <h3 className={sectionLabelClass}>Pedido de eliminação de dados (LGPD)</h3>
            <p id="case-erasure-hint" className="mt-2 text-xs text-foreground-muted">
                {retentionText(retentionUntil)}
            </p>
            <Form
                action={`/erp/juridico/cases/${caseId}/pedidos-eliminacao`}
                method="post"
                options={{ preserveScroll: true }}
                className="mt-2 flex flex-wrap items-end gap-2"
            >
                {({ errors, processing }) => (
                    <>
                        <FormField
                            id="case-erasure-received_on"
                            label="Data de recebimento do pedido"
                            error={errors.received_on}
                        >
                            <Input name="received_on" type="date" required aria-describedby="case-erasure-hint" />
                        </FormField>
                        <Button type="submit" size="sm" disabled={processing}>
                            Registrar pedido
                        </Button>
                    </>
                )}
            </Form>
        </div>
    );
}
