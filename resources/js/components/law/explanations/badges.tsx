import { Swap } from '@/components/motion';
import { Badge, Notice } from '@/components/ui';

import { explanationStatusLabel, explanationStatusTone, explanationText as t } from '../../../i18n/caseActExplanations';
import type { CaseActExplanationView } from './types';

export function ExplanationStatusBadge({ explanation }: { explanation: CaseActExplanationView }) {
    return (
        <Badge
            tone={explanationStatusTone(explanation.status)}
            dot
            data-explanation-status={explanation.status}
            title={explanation.status_label}
        >
            <Swap value={explanation.status}>
                {explanationStatusLabel(explanation.status, explanation.status_label)}
            </Swap>
        </Badge>
    );
}

function whatsappLabel(mode: CaseActExplanationView['whatsapp_channel_mode']): string {
    if (mode === 'session_24h') return t.badges.whatsappSession;
    if (mode === 'utility_template') return t.badges.whatsappTemplate;
    return t.badges.whatsappSent;
}

/** Delivery badges: Portal visibility and the WhatsApp channel the message went out on. */
export function DeliveryBadges({ explanation }: { explanation: CaseActExplanationView }) {
    return (
        <>
            {explanation.portal_visible && (
                <Badge tone="success" data-portal-visible>
                    {t.badges.portal}
                </Badge>
            )}
            {explanation.whatsapp_sent_at && (
                <Badge tone="info" data-whatsapp-mode={explanation.whatsapp_channel_mode ?? 'unknown'}>
                    {whatsappLabel(explanation.whatsapp_channel_mode)}
                </Badge>
            )}
        </>
    );
}

function guardTriggered(explanation: CaseActExplanationView): boolean {
    return explanation.used_fallback && (explanation.guard_rejected_tokens ?? []).length > 0;
}

/** The warning shown when the numeric-fact guard replaced a suggested text that cited facts it could not verify. */
export function GuardNotice({ explanation }: { explanation: CaseActExplanationView }) {
    if (!guardTriggered(explanation)) return null;
    return (
        <Notice tone="warning" role="note" data-guard="rejected" className="mt-3">
            {t.guard.rejected(explanation.guard_rejected_tokens)}
        </Notice>
    );
}

/** Calm guard badge: verified facts or the deterministic template. Nothing when the notice above applies. */
export function GuardBadge({ explanation }: { explanation: CaseActExplanationView }) {
    if (guardTriggered(explanation)) return null;
    if (explanation.used_fallback) {
        return (
            <Badge tone="neutral" data-guard="fallback">
                {t.guard.fallback}
            </Badge>
        );
    }
    return (
        <Badge tone="success" data-guard="verified">
            {t.guard.verified}
        </Badge>
    );
}
