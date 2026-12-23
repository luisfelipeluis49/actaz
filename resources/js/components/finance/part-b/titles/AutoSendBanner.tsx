import { router } from '@inertiajs/react';
import { useState } from 'react';

import { collectionText } from '../../../../i18n/finance-collection';
import { Button, Notice } from '../../../ui';
import { staying } from '../forms/staying';

type AutoSendBannerProps = {
    enabled: boolean;
    canManage: boolean;
};

function AutoSendToggle({ enabled, saving, onToggle }: { enabled: boolean; saving: boolean; onToggle: () => void }) {
    return (
        <Button
            size="sm"
            variant={enabled ? 'secondary' : 'primary'}
            disabled={saving}
            aria-pressed={enabled}
            onClick={onToggle}
        >
            {enabled ? collectionText.autoSendDisable : collectionText.autoSendEnable}
        </Button>
    );
}

/** Firm-level automatic billing reminder sending status and toggle (#437). */
export function AutoSendBanner({ enabled, canManage }: AutoSendBannerProps) {
    const [saving, setSaving] = useState(false);

    const toggle = () => {
        setSaving(true);
        router.patch(
            '/erp/financeiro/lembretes/configuracoes',
            { auto_send: !enabled },
            { ...staying(), onFinish: () => setSaving(false) },
        );
    };

    const action = canManage ? <AutoSendToggle enabled={enabled} saving={saving} onToggle={toggle} /> : undefined;

    return (
        <Notice
            role="status"
            tone={enabled ? 'info' : 'warning'}
            title={enabled ? collectionText.autoSendOnTitle : collectionText.autoSendOffTitle}
            action={action}
        >
            <p className="mt-0.5 text-xs leading-relaxed">
                {enabled ? collectionText.autoSendOnDescription : collectionText.autoSendOffDescription}
            </p>
        </Notice>
    );
}
