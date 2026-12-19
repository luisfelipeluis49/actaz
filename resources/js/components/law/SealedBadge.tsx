import { Badge } from '@/components/ui';

/** "Segredo de justiça" marker (Art. 189 CPC, #28). Shown only to users who may see the case. */
export default function SealedBadge() {
    return <Badge tone="warning">Segredo de justiça</Badge>;
}
