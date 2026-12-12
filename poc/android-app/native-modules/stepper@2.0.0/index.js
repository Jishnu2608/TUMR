import { requireNativeModule } from 'expo';

export const advance = (by) => requireNativeModule('Stepper').advance(by);
