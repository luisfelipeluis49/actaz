import { cn } from '../ui';
import { CheckList, Icon, Wrap } from './blocks';
import ProductScreen from './ProductScreen';
import type { ProductModule } from './produtos-data';

/**
 * The module's screens. The assistant shows its plan and then the answer; the portal also shows
 * what the client sees on a phone, a real phone view.
 */
function ModuleScreens({ item }: { item: ProductModule }) {
    if (item.screen === 'plano') {
        return (
            <div className="flex flex-col items-center gap-10">
                <ProductScreen id="plano" />
                {/* Too dense to read on a phone, where the plan alone tells the story. */}
                <ProductScreen id="resposta" className="max-sm:hidden" />
            </div>
        );
    }
    if (item.screen !== 'portal') return <ProductScreen id={item.screen} />;
    return (
        <div className="flex flex-col items-center gap-10">
            <ProductScreen id="portal" className="max-sm:hidden" />
            <ProductScreen id="portalCelular" className="max-w-[280px]!" />
        </div>
    );
}

/** One module: text on one side, the screen on the other; the sides alternate and stack on mobile. */
export default function ProductSection({ item, index }: { item: ProductModule; index: number }) {
    const odd = index % 2 === 1;
    return (
        <section
            id={item.id}
            aria-labelledby={`${item.id}-titulo`}
            className={cn('scroll-mt-4 py-24 lg:py-32', odd ? 'bg-(--mk-surface)' : 'bg-(--mk-page)')}
        >
            <Wrap
                className={cn(
                    'flex flex-col items-center gap-x-18 gap-y-16',
                    odd ? 'lg:flex-row-reverse' : 'lg:flex-row',
                )}
            >
                <div className="flex w-full flex-[1_1_400px] flex-col gap-5">
                    <span className="flex items-center gap-2.5 text-base font-semibold text-(--mk-link)">
                        <Icon d={item.icon} size={22} stroke={1.7} />
                        {item.label}
                    </span>
                    <h2 id={`${item.id}-titulo`} className="mk-h m-0 text-[clamp(34px,3.8vw,52px)]">
                        {item.title}
                    </h2>
                    <p className="mk-lead m-0 max-w-[520px]">{item.lead}</p>
                    <CheckList
                        items={item.features.map((f) => (
                            <>
                                <strong className="font-semibold">{f.t}.</strong>{' '}
                                <span className="text-(--mk-muted)">{f.d}</span>
                            </>
                        ))}
                    />
                </div>
                <div className="w-full min-w-0 flex-[1.35_1_560px]">
                    <ModuleScreens item={item} />
                </div>
            </Wrap>
        </section>
    );
}
