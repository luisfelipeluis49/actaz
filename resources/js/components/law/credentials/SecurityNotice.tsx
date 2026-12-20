import { credentialsText } from '../../../i18n/filingCredentials';
import { SectionCard } from '../../deadlines/surface';

const t = credentialsText.security;

/** ADR 0079 guarantees: Cloud A3 first, A1 opt-in, per-firm envelope encryption, purge, no CAPTCHA bypass. */
export default function SecurityNotice() {
    return (
        <SectionCard id="cred-security" title={t.title}>
            <ul className="list-disc space-y-2 pl-5 text-sm text-foreground" data-cred="security">
                {t.items.map((item) => (
                    <li key={item}>{item}</li>
                ))}
            </ul>
        </SectionCard>
    );
}
