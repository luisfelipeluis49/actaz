import { Wrap } from '../../components/marketing/blocks';
import { AiBoundary, ControlsSection, Pillars, SecurityContact } from '../../components/marketing/SegurancaSections';
import MarketingLayout from '../../layouts/MarketingLayout';

function SecurityHero() {
    return (
        <section className="mk-hero-themis-sec text-(--mk-salvia)">
            <Wrap className="flex flex-col gap-7 pt-48 pb-36 lg:pt-52">
                <h1 className="mk-h1 m-0 max-w-[820px] text-[clamp(48px,6.2vw,90px)]">
                    O sigilo do cliente não é uma configuração opcional
                </h1>
                <p className="m-0 max-w-[540px] text-xl text-(--mk-muted-dark)">
                    Segurança, LGPD e sigilo profissional orientam como os dados são guardados, quem pode vê-los e o que
                    pode ou não sair do sistema.
                </p>
                <p className="m-0 max-w-[560px] text-[15px] text-(--mk-muted-dark-2)">
                    LGPD, Lei 13.709/2018. Estatuto da Advocacia, Lei 8.906/1994. Segredo de justiça, Art. 189 do CPC.
                    Digitalização, Decreto 10.278/2020.
                </p>
            </Wrap>
        </section>
    );
}

/** /seguranca: architecture of confidentiality, admin controls, the AI boundary and a contact CTA. */
export default function Seguranca() {
    return (
        <MarketingLayout headerTone="clear">
            <SecurityHero />
            <Pillars />
            <ControlsSection />
            <AiBoundary />
            <SecurityContact />
        </MarketingLayout>
    );
}
