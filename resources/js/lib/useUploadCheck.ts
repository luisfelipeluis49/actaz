import { usePage } from '@inertiajs/react';
import { useState } from 'react';

import { refusedWords, sizeProblem } from './upload-limit';

export type UploadKind =
    | 'document'
    | 'proof'
    | 'expense_receipt'
    | 'invoice_xml'
    | 'bank_statement'
    | 'logo'
    | 'favicon'
    | 'certificate';

export function useUploadLimit(kind: UploadKind): number | undefined {
    const props = usePage().props as { upload_limits?: Partial<Record<UploadKind, number>> };
    return props.upload_limits?.[kind];
}

/**
 * For a file field: `take` gives back the file, or `null` and the reason when it is too large (the field is cleared,
 * so it can be chosen again). `onHttpException` turns a `413` into words at the same field, not a box over the page.
 */
export function useUploadCheck(kind: UploadKind) {
    const max = useUploadLimit(kind);
    const [problem, setProblem] = useState<string | null>(null);
    const take = (input: HTMLInputElement): File | null => {
        const file = input.files?.[0] ?? null;
        const words = sizeProblem(file, max);
        setProblem(words);
        if (words) input.value = '';
        return words ? null : file;
    };
    const onHttpException = (response: { status: number }) => {
        if (response.status !== 413) return undefined;
        setProblem(refusedWords(max));
        return false;
    };
    return { max, problem, take, onHttpException };
}
