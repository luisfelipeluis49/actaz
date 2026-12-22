import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { Button, Dialog, FormField, Input } from '@/components/ui';

import { formatIsoDateBR } from '../../../i18n/cases';

const FORM_ID = 'case-erasure-form';

function retentionText(retentionUntil: string | null): string {
    return retentionUntil
        ? `Os dados do processo são conservados até ${formatIsoDateBR(retentionUntil)} (5 anos após o arquivamento definitivo) para o exercício regular de direitos (LGPD, art. 7º, VI). Pedidos recebidos antes disso são recusados, e a recusa fica registrada.`
        : 'Enquanto o processo não for arquivado definitivamente, os dados são conservados para o exercício regular de direitos (LGPD, art. 7º, VI); o prazo de 5 anos começa no arquivamento. Pedidos de eliminação são recusados, e a recusa fica registrada.';
}

function ErasureFields({ retentionUntil, error }: { retentionUntil: string | null; error?: string }) {
    return (
        <>
            <p id="case-erasure-hint" className="text-sm leading-relaxed text-foreground">
                {retentionText(retentionUntil)}
            </p>
            <FormField
                id="case-erasure-received_on"
                label="Data de recebimento do pedido"
                error={error}
                className="max-w-56"
            >
                <Input name="received_on" type="date" required aria-describedby="case-erasure-hint" />
            </FormField>
        </>
    );
}

type FormProps = {
    caseId: number;
    retentionUntil: string | null;
    onSaving: (saving: boolean) => void;
    onDone: () => void;
};

function ErasureForm({ caseId, retentionUntil, onSaving, onDone }: FormProps) {
    return (
        <Form
            id={FORM_ID}
            action={`/erp/juridico/cases/${caseId}/pedidos-eliminacao`}
            method="post"
            options={{ preserveScroll: true }}
            onStart={() => onSaving(true)}
            onFinish={() => onSaving(false)}
            onSuccess={onDone}
            className="space-y-4"
        >
            {({ errors }) => <ErasureFields retentionUntil={retentionUntil} error={errors.received_on} />}
        </Form>
    );
}

/** A data subject's erasure request on the case's data (LGPD, #105): rare, so it opens from "Mais". */
export default function ErasureRequest({
    open,
    onClose,
    ...form
}: Pick<FormProps, 'caseId' | 'retentionUntil'> & { open: boolean; onClose: () => void }) {
    const [saving, setSaving] = useState(false);
    return (
        <Dialog
            open={open}
            onClose={onClose}
            title="Pedido de eliminação de dados"
            footer={
                <>
                    <Button variant="secondary" onClick={onClose}>
                        Cancelar
                    </Button>
                    <Button type="submit" form={FORM_ID} variant="danger" loading={saving}>
                        Registrar pedido
                    </Button>
                </>
            }
        >
            <ErasureForm {...form} onSaving={setSaving} onDone={onClose} />
        </Dialog>
    );
}
