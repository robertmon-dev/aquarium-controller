const RELATIVE = /^\.{1,2}\//;

export async function resolve(specifier, context, next) {
  try {
    return await next(specifier, context);
  } catch (error) {
    if (error?.code !== "ERR_MODULE_NOT_FOUND" || !RELATIVE.test(specifier)) {
      throw error;
    }
    for (const suffix of [".ts", "/index.ts"]) {
      try {
        return await next(`${specifier}${suffix}`, context);
      } catch {
        continue;
      }
    }
    throw error;
  }
}
