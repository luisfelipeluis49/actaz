export {
    type GlassCapability,
    type GlassEnvironment,
    type GlassLevel,
    type GlassMode,
    GLASS_MEDIA_QUERIES,
    readGlassEnvironment,
    resolveGlassMode,
    SSR_GLASS_ENVIRONMENT,
    supportsBackdropFilter,
    watchGlassEnvironment,
} from './capabilities';
export { MAX_WEBGL_SURFACES, SurfaceBudget } from './budget';
export {
    type GlassRenderOptions,
    type GlassSlot,
    GlassManager,
    getGlassManager,
    setGlassManagerForTesting,
} from './manager';
export { glassSettings, useGlassCapability, useGlassCanvas } from './useGlass';
export { CLEAR_STRENGTH, FROSTED_STRENGTH } from './shaders';
