import { requireNativeModule } from 'expo';

export const step = () => requireNativeModule('Stepper').step();
