#version 330
// The right operand writes the destination: `x=x+f()` must not become `x+=f()`.
uniform float u;
out float r;
float x = 1.0;
float bump() { x = x * 4.0; return 1.0; }
float side(inout float v) { v = 10.0; return 2.0; }
float pureHelper(float v) { return v * 0.5; }
void main() {
    x = x + bump();
    float y = u;
    y = y + side(y);
    float z = u;
    z = z + (z = 3.0);
    float w = u;
    w = w + (w++);
    float k = u;
    k = k * modf(1.5, k);
    float ok = u;
    ok = ok + pureHelper(u);
    r = x + y + z + w + k + ok;
    gl_Position = vec4(r);
}
