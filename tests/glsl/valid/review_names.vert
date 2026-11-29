#version 450
layout(std140) uniform Inputs { float a; };
struct Payload { float longMember; };
struct Wrapper { Payload inner; };
uniform Wrapper data;
void main() {
    float longValue = data.inner.longMember;
    gl_Position = vec4(longValue);
}
