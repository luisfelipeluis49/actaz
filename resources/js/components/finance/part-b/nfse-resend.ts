import { invoicingText as text } from '../../../i18n/invoicing';
import type { NfseDocumentSummary, NfsePreview } from './invoicing-types';

const t = text.nfse;

/**
 * What a reused DPS number means. Only a note the authority did not find is sent again byte for byte;
 * an interrupted `preparada` is built and signed anew. The listed document may belong to the other
 * environment, and then nothing more than the number is claimed.
 */
export function resendOf(preview: NfsePreview, previous: NfseDocumentSummary | undefined) {
    if (!preview.is_same_id_resend) return null;
    const known = previous?.environment === preview.environment ? previous.status : undefined;
    if (known === 'nao_localizada') return { notice: t.sameIdResendNotice, button: t.confirmResend };
    const notice = known === 'preparada' ? t.interruptedResendNotice : t.sameNumberNotice;
    return { notice, button: t.confirmIssue };
}
