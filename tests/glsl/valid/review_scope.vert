#version 450 core
#define TWICE(v) ((v) + (v))
const int arrayLength = 2;
const float outerValue = 3.;
struct Record { float rgb; float amount; };
float overloaded(float outerValue) { return outerValue; }
float overloaded(int innerValue) { return float(innerValue); }
void main() {
    Record r = Record(.5, 1.e-5);
    float arr[arrayLength] = float[arrayLength](1.0, 2.0);
    float value = outerValue;
    {
        float outerValue = outerValue;
        value += outerValue;
    }
    for (int outerValue = 0; outerValue < arr.length(); ++outerValue) {
        value += overloaded(outerValue) + arr[outerValue];
    }
    vec3 rgb = vec3(value, r.rgb, r.amount);
    value = value - -value + ++rgb.x;
    gl_Position = vec4(rgb.rgb, TWICE(value));
}
