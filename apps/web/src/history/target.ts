declare const __INFLUX_ORG__: string | undefined;
declare const __INFLUX_BUCKET__: string | undefined;

export const ORG = typeof __INFLUX_ORG__ === "string" ? __INFLUX_ORG__ : "home";
export const BUCKET = typeof __INFLUX_BUCKET__ === "string" ? __INFLUX_BUCKET__ : "aquarium";
