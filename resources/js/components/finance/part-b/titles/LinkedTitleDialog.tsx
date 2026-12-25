import { Link } from '@inertiajs/react';

import { financeText } from '../../../../i18n/finance';
import { Button, buttonClasses, Dialog, Notice } from '../../../ui';
import type { FinanceTitle, LinkedTitle } from '../titles-types';

const text = financeText.linkedTitle;

type LinkedTitleDialogProps = { title: FinanceTitle; origin: LinkedTitle; onClose: () => void };

/** Stands in the place of the form to cancel: the server cancels such a title only with its invoice or fee event. */
export function LinkedTitleDialog({ title, origin, onClose }: LinkedTitleDialogProps) {
    const words = text[origin.source];
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                {financeText.ownTitle.understood}
            </Button>
            {origin.href && (
                <Link href={origin.href} className={buttonClasses('primary')}>
                    {words.open}
                </Link>
            )}
        </>
    );
    return (
        <Dialog
            open
            onClose={onClose}
            title={financeText.ownTitle.cancelTitle}
            description={[title.description, title.contact_name].filter(Boolean).join(' · ')}
            footer={footer}
        >
            <Notice tone="info" title={words.title}>
                <p className="mt-1">{words.text}</p>
                {!origin.href && <p className="mt-1">{text.noAccess}</p>}
            </Notice>
        </Dialog>
    );
}
