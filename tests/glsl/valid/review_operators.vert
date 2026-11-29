#version 450
layout(location = 0) in vec2 inputVector;
layout(location = 1) in mat2 inputMatrix;
float adjustValue(float namedParameter);
float adjustValue(float n) { return n; }
struct Cell { float value; };
void main() {
    vec2 rowVector = inputVector;
    mat2 leftMatrix = inputMatrix;
    rowVector = rowVector * inputMatrix;
    leftMatrix = leftMatrix * mat2(1., 2., 3., 4.);
    Cell cells[2] = Cell[2](Cell(.5), Cell(1.e-5));
    int i = 0;
    cells[i++].value += float(0x10u);
    float x = - -1. + +cells[0].value;
    float y = 1. + ++x;
    double d = 1.0lf;
    y = x > 0. ? (x = y, x / 1e10) : (x = y + float(d));
    gl_Position = vec4(rowVector + leftMatrix * inputVector, adjustValue(y), x);
}
