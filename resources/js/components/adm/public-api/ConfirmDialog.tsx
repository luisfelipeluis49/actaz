import { publicApiText } from '../../../i18n/publicApi';
import { Button, Dialog } from '../../ui';
import { errorText } from '../AdmUi';

type Props = {
    open: boolean;
    title: string;
    body: string;
    confirmLabel: string;
    tone?: 'danger' | 'primary';
    processing: boolean;
    error?: string;
    onConfirm: () => void;
    onClose: () => void;
};

/** Accessible confirmation for destructive or irreversible actions (rotate, revoke, delete). */
export function ConfirmDialog({ open, title, body, confirmLabel, tone = 'danger', processing, error, ...rest }: Props) {
    const footer = (
        <>
            <Button variant="secondary" onClick={rest.onClose} disabled={processing} data-autofocus>
                {publicApiText.cancel}
            </Button>
            <Button
                variant={tone}
                onClick={rest.onConfirm}
                loading={processing}
                loadingLabel={publicApiText.processing}
                data-action="confirm"
            >
                {confirmLabel}
            </Button>
        </>
    );
    return (
        <Dialog open={open} onClose={rest.onClose} title={title} description={body} footer={footer} size="sm">
            {error && (
                <p role="alert" className={errorText}>
                    {error}
                </p>
            )}
        </Dialog>
    );
}
