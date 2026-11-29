#version 450
#define CALL_IMPL(x,y) x ## y ()
float makeLongValue() { return 1.; }
void main(){ gl_Position=vec4(CALL_IMPL(make,LongValue)); }
