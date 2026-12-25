import { useForm } from '@inertiajs/react';

import { useUploadCheck } from '../../../../lib/useUploadCheck';
import { Button, useToast } from '../../../ui';
import { FileDrop } from '../../part-b/forms/FileDrop';
import { staying } from '../../part-b/forms/staying';
import { type Expense, EXPENSES_URL } from './types';

function useReceipt(expense: Expense) {
    const form = useForm<{ receipt: File | null }>({ receipt: null });
    const { notify } = useToast();
    const choose = (file: File | null) => {
        form.clearErrors();
        form.setData('receipt', file);
    };
    const saved = () => {
        form.reset();
        notify({ tone: 'success', title: 'Comprovante anexado' });
    };
    const check = useUploadCheck('expense_receipt');
    const send = () =>
        form.post(`${EXPENSES_URL}/${expense.id}/comprovantes`, {
            ...staying(saved),
            onHttpException: check.onHttpException,
        });
    return { form, check, choose, send };
}

/** A receipt cannot be taken back once sent, so choosing the file and sending it are two steps. */
export function ReceiptUpload({ expense }: { expense: Expense }) {
    const { form, check, choose, send } = useReceipt(expense);
    const error = check.problem ?? form.errors.receipt;
    return (
        <form
            className="mt-2 grid gap-1.5"
            onSubmit={(event) => {
                event.preventDefault();
                send();
            }}
        >
            <FileDrop
                shape="row"
                name="receipt"
                aria-label={`Comprovante de ${expense.description}`}
                accept="application/pdf,image/jpeg,image/png"
                maxBytes={check.max}
                file={form.data.receipt}
                onFile={choose}
                invitation="Arraste o comprovante ou escolha o arquivo"
                hint="PDF, JPEG ou PNG, até 10 MB"
            >
                <Button type="submit" size="sm" loading={form.processing}>
                    Anexar
                </Button>
            </FileDrop>
            {error && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </form>
    );
}
