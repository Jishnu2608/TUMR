import { requireNativeModule } from 'expo';

export const level = () => requireNativeModule('BatteryLite').level();
